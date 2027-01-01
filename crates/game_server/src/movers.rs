// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::TICK_SECONDS;
use game_shared::protocol::MAX_PRESSES;
use glam::Vec3;
use physics_api::{Bounds, Motion, Physics, PlayerState, Pose};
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
}

/// Something that is not where the map puts it, or was not at some time.
pub struct Moved {
    /// Position in `Map::movers`.
    pub index: u16,
    pub motion: Motion,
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
        Self {
            list: world.ids().filter_map(mover).collect(),
        }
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
        let is_loose = |mover: &Mover| world.body(mover.entity).is_ok_and(|body| body.loose);
        let (loose, fixed): (Vec<usize>, Vec<usize>) =
            (0..self.list.len()).partition(|i| is_loose(&self.list[*i]));
        let paths = world.paths().clone();
        let before: Vec<Pose> = loose.iter().map(|i| self.list[*i].pose).collect();
        for (n, i) in loose.iter().chain(&fixed).copied().enumerate() {
            if n == loose.len() {
                let mut around = Around {
                    loose: &loose,
                    world,
                    physics,
                    players,
                };
                self.separate(&before, &mut around);
            }
            let mover = &mut self.list[i];
            // Nobody sees pieces of what was hidden.
            let breaks = !mover.pose.is_gone() && world.broken().contains(&mover.entity);
            let broken = breaks.then(|| Motion::broken(mover.pose, tick));
            let motion = if let Ok(body) = world.body_mut(mover.entity) {
                let to = body.motion.at(tick, &paths);
                let jumped = std::mem::take(&mut body.jumped) || body.motion.is_still();
                let appears = mover.pose.is_gone() || jumped;
                body.blocked = false;
                if body.carried_by.is_some() {
                    // Clients put it in front of whoever carries it.
                    mover.pose = Pose::GONE;
                    physics.place_mover(mover.index, mover.pose);
                    body.is_there = false;
                    mover.motion = body.motion;
                    mover.has_moved = true;
                    continue;
                }
                if body.hidden || (to != mover.pose && appears) {
                    let is_free = !body.hidden && {
                        physics.place_mover(mover.index, to);
                        !is_anyone_inside(&body.bounds, to, physics, players)
                    };
                    mover.pose = if is_free { to } else { Pose::GONE };
                    physics.place_mover(mover.index, mover.pose);
                    body.is_there = is_free;
                    if is_free {
                        body.motion
                    } else if mover.motion.broke().is_some() {
                        // Whoever hears of it late still sees the pieces.
                        mover.motion
                    } else {
                        broken.unwrap_or(Motion::gone())
                    }
                } else {
                    let (index, from, pushes) = (mover.index, mover.pose, !body.loose);
                    let mut blocked = to != from && !physics.move_mover(index, to, players);
                    if to != from && pushes && !blocked && !loose.is_empty() {
                        let mut around = Around {
                            loose: &loose,
                            world,
                            physics,
                            players,
                        };
                        blocked = !self.push(i, from, to, &mut around);
                        if blocked {
                            physics.move_mover(index, from, players);
                        }
                    }
                    let mover = &mut self.list[i];
                    let body = world.body_mut(mover.entity).expect("it was just there");
                    body.blocked = blocked;
                    if body.blocked {
                        body.motion = Motion::still(mover.pose);
                    } else {
                        mover.pose = to;
                    }
                    body.motion
                }
            } else if mover.is_gone {
                continue;
            } else {
                // The entity was removed, and its shapes with it.
                mover.is_gone = true;
                mover.pose = Pose::GONE;
                physics.place_mover(mover.index, mover.pose);
                broken.unwrap_or(Motion::gone())
            };
            self.tell(i, motion);
        }
        // From what clients hear, so that they calculate the same.
        for mover in &self.list {
            let before = mover.motion.at(tick.saturating_sub(1), &paths);
            physics.set_before(mover.index, before, TICK_SECONDS);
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
        self.list[i].pose = to;
        if let Ok(body) = around.world.body_mut(entity) {
            body.motion = Motion::still(to);
        }
        self.tell(i, Motion::still(to));
        true
    }

    /// The entity with this position in `Map::movers`.
    pub fn entity(&self, index: usize) -> Option<EntityId> {
        let mover = self.list.iter().find(|mover| mover.index == index)?;
        Some(mover.entity)
    }

    /// Where something with this position in `Map::movers` is.
    pub fn pose(&self, index: usize) -> Option<Pose> {
        let mover = self.list.iter().find(|mover| mover.index == index)?;
        Some(mover.pose)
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
    pub fn moved(&self) -> impl Iterator<Item = Moved> {
        let moved = self.list.iter().filter(|mover| mover.has_moved);
        moved.map(|mover| {
            let broke = mover.motion.broke().map(|(pose, _)| pose);
            let pose = broke.unwrap_or(mover.pose);
            Moved {
                index: mover.index as u16,
                motion: mover.motion,
                bounds: (!pose.is_gone()).then(|| pose.bounds(mover.bounds)),
            }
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
