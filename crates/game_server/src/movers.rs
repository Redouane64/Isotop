// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::TICK_SECONDS;
use game_shared::protocol::{Course, MAX_PRESSES};
use glam::Vec3;
use physics_api::{Bounds, Motion, Physics, PlayerState, Pose, Way};
use world::{EntityId, PlayerId, World};

/// How many times its own step something may push a loose thing in one tick.
const PUSHES: u32 = 3;
/// How many of them can be in each other's way.
const MAX_PUSHED: usize = 6;
/// In metres, between things that were in each other.
const APART: f32 = 0.001;
/// How far one of them goes up at once.
const MOST_UP: f32 = 0.2;

/// What is further in something than this does not lie on it, in metres.
const MOST_SUNK: f32 = 0.02;

/// Ticks for which snapshots repeat that a button was pressed.
const PRESS_REPEATED: u32 = 20;

/// No world has so many entities.
const NO_ENTITY: EntityId = EntityId::from_bits(u64::MAX);

/// Doors, lifts and other entities with shapes: moves them as their logic says,
/// and chooses what players have to be told about them.
pub struct Movers {
    list: Vec<Mover>,
    /// The place of each in `list`, by its position in `Map::movers`.
    places: Vec<Option<usize>>,
}

/// Something that is not where the map puts it, or was not at some time.
pub struct Moved {
    /// Position in `Map::movers`.
    pub index: u16,
    pub course: Course,
    /// The box around it now, or before it broke. `None` while it is hidden.
    pub bounds: Option<Bounds>,
}

struct Mover {
    entity: EntityId,
    /// Position in `Map::movers`.
    index: usize,
    motion: Motion,
    /// `Pose::GONE` while it is hidden.
    pose: Pose,
    /// Its entity was removed.
    is_gone: bool,
    /// The box around it where the map puts it.
    bounds: Bounds,
    /// Clients can't know where it is without being told.
    has_moved: bool,
}

/// What a mover that pushes others has to deal with.
struct Around<'a, 'b> {
    /// Positions in `Movers::list`.
    loose: &'a [usize],
    world: &'a mut World,
    physics: &'a mut dyn Physics,
    players: &'a mut [&'b mut PlayerState],
    /// What was pushed by what moves now.
    shifts: Vec<Shift>,
}

/// A loose thing that was pushed, as it was before.
struct Shift {
    /// Position in `Movers::list`.
    i: usize,
    pose: Pose,
    /// Of its body, and what players hear of.
    motions: [Motion; 2],
    has_moved: bool,
}

impl Movers {
    pub fn new(world: &World) -> Self {
        let mover = |entity| {
            let body = world.body(entity).ok()?;
            Some(Mover {
                entity,
                index: body.mover,
                motion: Motion::default(),
                pose: Pose::HOME,
                is_gone: false,
                bounds: body.bounds,
                has_moved: false,
            })
        };
        let list: Vec<Mover> = world.ids().filter_map(mover).collect();
        let count = list.iter().map(|mover| mover.index + 1).max();
        let mut places = vec![None; count.unwrap_or(0)];
        for (place, mover) in list.iter().enumerate() {
            places[mover.index] = Some(place);
        }
        Self { list, places }
    }

    /// After the world was restored, whose entities have other ids. What the save lacks
    /// is gone.
    pub fn restore(&mut self, world: &World) {
        for mover in &mut self.list {
            mover.entity = world.entity_of(mover.index).unwrap_or(NO_ENTITY);
            let body = world.body(mover.entity).ok().filter(|body| body.is_there);
            let motion = body.map_or(Motion::gone(), |body| body.motion);
            mover.pose = motion.at(world.tick(), world.paths());
        }
    }

    /// Moves everything to its place at this tick, after the logic of the world
    /// ran.
    pub fn step(
        &mut self,
        tick: u32,
        world: &mut World,
        physics: &mut dyn Physics,
        players: &mut [&mut PlayerState],
    ) {
        // Loose things know already where their ground goes. Whatever else is then
        // still inside them pushes them.
        let is = |i: &usize, what: fn(&world::Body) -> bool| {
            world.body(self.list[*i].entity).is_ok_and(what)
        };
        let (free, others): (Vec<usize>, Vec<usize>) =
            (0..self.list.len()).partition(|i| is(i, |body| body.free.is_some()));
        let (loose, fixed): (Vec<usize>, Vec<usize>) =
            others.into_iter().partition(|i| is(i, |body| body.loose));
        let paths = world.paths().clone();
        let before: Vec<Pose> = loose.iter().map(|i| self.list[*i].pose).collect();
        let mut around = Around {
            loose: &loose,
            world,
            physics,
            players,
            shifts: Vec::new(),
        };
        for i in free {
            // Something else moves them later. Here they only appear and go away.
            self.settle(i, tick, &mut around);
        }
        for i in &loose {
            self.advance(&[*i], tick, &mut around);
        }
        self.separate(&before, &mut around);
        for train in self.trains(fixed, around.world) {
            self.advance(&train, tick, &mut around);
        }
        // From what clients hear, so that they calculate the same.
        for mover in &self.list {
            let before = mover.motion.at(tick.saturating_sub(1), &paths);
            physics.set_before(mover.index, before, TICK_SECONDS);
        }
    }

    /// Those that follow each other, and any other one alone. Each train begins with the one
    /// that goes first, so that it makes room for the next one.
    fn trains(&self, fixed: Vec<usize>, world: &World) -> Vec<Vec<usize>> {
        let in_train = |i: usize| {
            let front = world
                .front(self.list[i].entity)
                .and_then(|(front, behind)| {
                    let body = world.body(front).ok()?;
                    let goes_back =
                        matches!(body.motion.way(), Way::Follow(follow) if follow.goes_back());
                    let order = if goes_back {
                        -behind.distance
                    } else {
                        behind.distance
                    };
                    Some((self.place(body.mover)?, order))
                });
            let (front, order) = front.unwrap_or((i, 0.0));
            (front, order, i)
        };
        let mut all: Vec<_> = fixed.into_iter().map(in_train).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let trains = all.chunk_by(|a, b| a.0 == b.0);
        trains
            .map(|train| train.iter().map(|(_, _, i)| *i).collect())
            .collect()
    }

    /// Moves everything in a train to its place, or nothing if anyone has no room.
    fn advance(&mut self, train: &[usize], tick: u32, around: &mut Around) {
        let mut moves = Vec::new();
        for &i in train {
            moves.extend(self.settle(i, tick, around).map(|to| (i, to)));
        }
        if self.move_together(&moves, around) {
            for (i, to) in &moves {
                self.list[*i].pose = *to;
            }
        } else {
            for &i in train {
                let Mover { entity, pose, .. } = self.list[i];
                // One that was removed has no motion.
                let _ = around.world.block(entity, pose, tick.saturating_sub(1));
            }
            around.world.line_up();
        }
        for (i, _) in moves {
            if let Ok(body) = around.world.body(self.list[i].entity) {
                self.tell(i, body.motion);
            }
        }
    }

    /// Where something has to go that is there already. Others need no room: they are put
    /// where they belong, or taken away.
    fn settle(&mut self, i: usize, tick: u32, around: &mut Around) -> Option<Pose> {
        let Around {
            world,
            physics,
            players,
            ..
        } = around;
        let paths = world.paths().clone();
        let mover = &mut self.list[i];
        // Nobody sees pieces of what was hidden.
        let breaks = !mover.pose.is_gone() && world.broken().contains(&mover.entity);
        let broken = breaks.then(|| Motion::broken(mover.pose, tick));
        let Ok(body) = world.body_mut(mover.entity) else {
            if !std::mem::replace(&mut mover.is_gone, true) {
                // The entity was removed, and its shapes with it.
                mover.pose = Pose::GONE;
                physics.place_mover(mover.index, mover.pose);
                self.tell(i, broken.unwrap_or(Motion::gone()));
            }
            return None;
        };
        let to = body.motion.at(tick, &paths);
        let has_jumped = std::mem::take(&mut body.jumped);
        let jumped = has_jumped || body.motion.is_still();
        let appears = mover.pose.is_gone() || jumped;
        body.blocked = false;
        if body.carried_by.is_some() {
            // Clients put it in front of whoever carries it.
            mover.pose = Pose::GONE;
            physics.place_mover(mover.index, mover.pose);
            body.is_there = false;
            mover.motion = body.motion;
            mover.has_moved = true;
            return None;
        }
        if body.free.is_some() && !body.hidden && !mover.pose.is_gone() {
            if !has_jumped && (body.motion == mover.motion || to == mover.pose) {
                // It stays, also if a player is a little inside it.
                let motion = body.motion;
                self.tell(i, motion);
                return None;
            }
        } else if !body.hidden && (to == mover.pose || !appears) {
            return Some(to);
        }
        let is_free = !body.hidden && {
            physics.place_mover(mover.index, to);
            !is_anyone_inside(&body.bounds, to, &**physics, players)
        };
        mover.pose = if is_free { to } else { Pose::GONE };
        physics.place_mover(mover.index, mover.pose);
        body.is_there = is_free;
        let motion = if is_free {
            body.motion
        } else if mover.motion.broke().is_some() {
            // Whoever hears of it late still sees the pieces.
            mover.motion
        } else {
            broken.unwrap_or(Motion::gone())
        };
        self.tell(i, motion);
        None
    }

    /// Returns false if someone or something loose has no room. Then all are where they were.
    fn move_together(&mut self, moves: &[(usize, Pose)], around: &mut Around) -> bool {
        let moves = moves.iter().filter(|(i, to)| *to != self.list[*i].pose);
        let moves: Vec<(usize, Pose, Pose)> =
            moves.map(|(i, to)| (*i, self.list[*i].pose, *to)).collect();
        if moves.is_empty() {
            return true;
        }
        let by_index = moves.iter().map(|(i, _, to)| (self.list[*i].index, *to));
        let by_index: Vec<(usize, Pose)> = by_index.collect();
        let states: Vec<PlayerState> = around.players.iter().map(|player| **player).collect();
        if !around.physics.move_movers(&by_index, around.players) {
            return false;
        }
        around.shifts.clear();
        let has_room = moves.iter().all(|(i, from, to)| {
            // What is loose knows already where the others go.
            around.loose.binary_search(i).is_ok() || self.push(*i, *from, *to, around)
        });
        if !has_room {
            for (i, from, _) in moves {
                around.physics.place_mover(self.list[i].index, from);
            }
            for shift in std::mem::take(&mut around.shifts).into_iter().rev() {
                let mover = &mut self.list[shift.i];
                let [of_body, told] = shift.motions;
                (mover.pose, mover.motion, mover.has_moved) = (shift.pose, told, shift.has_moved);
                around.physics.place_mover(mover.index, mover.pose);
                if let Ok(body) = around.world.body_mut(mover.entity) {
                    body.motion = of_body;
                }
            }
            for (player, state) in around.players.iter_mut().zip(states) {
                **player = state;
            }
        }
        has_room
    }

    /// For something that moves freely and is here now.
    pub fn put_free(&mut self, index: usize, pose: Pose, motion: Motion) {
        if let Some(i) = self.place(index) {
            self.list[i].pose = pose;
            self.tell(i, motion);
        }
    }

    fn tell(&mut self, i: usize, motion: Motion) {
        let mover = &mut self.list[i];
        mover.has_moved |= motion != mover.motion;
        mover.motion = motion;
    }

    /// Loose things that all moved at once can be in each other now. The higher one
    /// gives way, or else both go back to where they were `before`.
    fn separate(&mut self, before: &[Pose], around: &mut Around) {
        let loose = around.loose;
        let has_moved = |list: &[Mover], n: usize| list[loose[n]].pose != before[n];
        let find_moved = |list: &[Mover]| -> Vec<usize> {
            (0..loose.len()).filter(|n| has_moved(list, *n)).collect()
        };
        let mut moved = find_moved(&self.list);
        for (n, &a) in loose.iter().enumerate() {
            // Nearly all of them lie still, and are not in each other.
            let others: Vec<usize> = match has_moved(&self.list, n) {
                true => (n + 1..loose.len()).collect(),
                false => moved.iter().copied().filter(|m| *m > n).collect(),
            };
            for m in others {
                let b = loose[m];
                let poses = [self.list[a].pose, self.list[b].pose];
                if poses == [before[n], before[m]] || poses.contains(&Pose::GONE) {
                    continue;
                }
                let bounds = |i: usize| {
                    let mover = &self.list[i];
                    let bounds = around.world.body(mover.entity).ok()?.bounds;
                    Some(mover.pose.bounds(bounds))
                };
                let (Some(one), Some(other)) = (bounds(a), bounds(b)) else {
                    continue;
                };
                let is_near = one.overlaps(&other);
                let index = |i: usize| self.list[i].index;
                if !is_near || !around.physics.is_in_mover(index(a), index(b)) {
                    continue;
                }
                let (low, high, up) = match one.min.z < other.min.z {
                    true => (a, b, one.max.z - other.min.z),
                    false => (b, a, other.max.z - one.min.z),
                };
                let by = Vec3::Z * (up + APART);
                let gives_way =
                    up < MOST_UP && self.shift(high, by, index(low), around, MAX_PUSHED);
                if !gives_way {
                    self.go_back(a, before[n], around);
                    self.go_back(b, before[m], around);
                }
                moved = find_moved(&self.list);
            }
        }
    }

    /// Unless a player is there now.
    fn go_back(&mut self, i: usize, pose: Pose, around: &mut Around) {
        let (index, entity) = (self.list[i].index, self.list[i].entity);
        if pose.is_gone() || !around.physics.move_mover(index, pose, around.players) {
            return;
        }
        self.list[i].pose = pose;
        if let Ok(body) = around.world.body_mut(entity) {
            body.motion = Motion::still(pose);
        }
        self.tell(i, Motion::still(pose));
    }

    /// Takes along the loose things that a mover has just moved into. Returns false
    /// if one of them has no room.
    fn push(&mut self, pusher: usize, from: Pose, to: Pose, around: &mut Around) -> bool {
        let index = self.list[pusher].index;
        for &i in around.loose {
            for n in 0.. {
                let mover = &self.list[i];
                if mover.pose.is_gone() || !around.physics.is_in_mover(index, mover.index) {
                    break;
                }
                let sunk = around.physics.sunk_into(mover.index, mover.pose, MOST_SUNK);
                let by = match sunk {
                    Some((ground, up)) if n == 0 && ground == index => Vec3::Z * up,
                    _ => {
                        let Bounds { min, max } = mover.pose.bounds(mover.bounds);
                        from.carry_by(to, (min + max) / 2.0)
                    }
                };
                // More than once if it was going the other way itself.
                if n == PUSHES || !self.shift(i, by, index, around, MAX_PUSHED) {
                    return false;
                }
            }
        }
        true
    }

    /// Moves a loose thing, and others that are in its way. `pusher` is no obstacle.
    fn shift(
        &mut self,
        i: usize,
        by: Vec3,
        pusher: usize,
        around: &mut Around,
        more: usize,
    ) -> bool {
        let Mover {
            index,
            pose,
            entity,
            ..
        } = self.list[i];
        for left in (0..=more).rev() {
            let hit = around.physics.sweep_mover(index, pose, by, Some(pusher));
            let Some(hit) = hit else { break };
            let is_next = |j: &usize| Some(self.list[*j].index) == hit.mover;
            let Some(next) = around.loose.iter().copied().find(is_next) else {
                return false;
            };
            if left == 0 || !self.shift(next, by, index, around, left - 1) {
                return false;
            }
        }
        let to = pose.moved(by);
        if !around.physics.move_mover(index, to, around.players) {
            return false;
        }
        let mover = &mut self.list[i];
        mover.pose = to;
        if let Ok(body) = around.world.body_mut(entity) {
            around.shifts.push(Shift {
                i,
                pose,
                motions: [body.motion, mover.motion],
                has_moved: mover.has_moved,
            });
            body.motion = Motion::still(to);
        }
        self.tell(i, Motion::still(to));
        true
    }

    fn place(&self, index: usize) -> Option<usize> {
        *self.places.get(index)?
    }

    /// The entity with this position in `Map::movers`.
    pub fn entity(&self, index: usize) -> Option<EntityId> {
        Some(self.list[self.place(index)?].entity)
    }

    /// Where something with this position in `Map::movers` is.
    pub fn pose(&self, index: usize) -> Option<Pose> {
        Some(self.list[self.place(index)?].pose)
    }

    /// All of them with their positions in `Map::movers`, and where they are.
    pub fn each(&self) -> impl Iterator<Item = (usize, EntityId, Pose)> {
        let movers = self.list.iter();
        movers.map(|mover| (mover.index, mover.entity, mover.pose))
    }

    /// Where all of them are, by their positions in `Map::movers`.
    pub fn poses(&self) -> impl Iterator<Item = (usize, Pose)> {
        self.list.iter().map(|mover| (mover.index, mover.pose))
    }

    /// The entities that still have shapes, the box around them where the map puts them,
    /// and where they are now.
    pub fn places<'a>(
        &'a self,
        world: &'a World,
    ) -> impl Iterator<Item = (EntityId, Bounds, Pose)> + 'a {
        self.list.iter().filter_map(|mover| {
            let bounds = world.body(mover.entity).ok()?.bounds;
            Some((mover.entity, bounds, mover.pose))
        })
    }

    /// What players carry, for each with their id.
    pub fn carried<'a>(&'a self, world: &'a World) -> impl Iterator<Item = (u16, PlayerId)> + 'a {
        self.list.iter().filter_map(|mover| {
            let by = world.body(mover.entity).ok()?.carried_by?;
            Some((mover.index as u16, by))
        })
    }

    /// All that clients may have to be told about.
    pub fn moved(&self, world: &World) -> impl Iterator<Item = Moved> {
        let moved = self.list.iter().filter(|mover| mover.has_moved);
        moved.map(|mover| {
            let broke = mover.motion.broke().map(|(pose, _)| pose);
            let pose = broke.unwrap_or(mover.pose);
            Moved {
                index: mover.index as u16,
                course: self
                    .behind(mover, world)
                    .unwrap_or(Course::Own(mover.motion)),
                bounds: (!pose.is_gone()).then(|| pose.bounds(mover.bounds)),
            }
        })
    }

    /// If clients can calculate the motion of something from that of another one.
    fn behind(&self, mover: &Mover, world: &World) -> Option<Course> {
        let (front, behind) = world.front(mover.entity)?;
        let leader = world.body(front).ok()?.mover;
        let Way::Follow(way) = self.list[self.place(leader)?].motion.way() else {
            return None;
        };
        let is_same = mover.motion == way.followed(behind).into();
        is_same.then_some(Course::Behind {
            leader: leader as u16,
            behind,
        })
    }

    /// The buttons that were pressed lately, newest first, and how many ticks ago.
    pub fn presses(&self, tick: u32, world: &World) -> Vec<(u16, u8)> {
        let ago = |mover: &Mover| {
            let ago = tick.checked_sub(world.body(mover.entity).ok()?.pressed?)?;
            (ago < PRESS_REPEATED).then_some((mover.index as u16, ago as u8))
        };
        let mut presses: Vec<_> = self.list.iter().filter_map(ago).collect();
        presses.sort_by_key(|(_, ago)| *ago);
        presses.truncate(MAX_PRESSES);
        presses
    }
}

/// Whether shapes with this box around them, which have just been put at `pose`,
/// would trap a player.
fn is_anyone_inside(
    shapes: &Bounds,
    pose: Pose,
    physics: &dyn Physics,
    players: &[&mut PlayerState],
) -> bool {
    let near = pose.bounds(*shapes);
    players.iter().any(|player| {
        let body = player.bounds();
        if !near.overlaps(&body) {
            return false;
        }
        let (middle, half) = ((body.min + body.max) / 2.0, (body.max - body.min) / 2.0);
        let contact = physics.sweep(middle, Vec3::ZERO, half);
        contact.is_some_and(|contact| contact.normal == Vec3::ZERO)
    })
}
