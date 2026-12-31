// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::TICK_SECONDS;
use game_shared::protocol::{MAX_MOTIONS, MAX_PRESSES};
use glam::Vec3;
use physics_api::{Bounds, Motion, Physics, PlayerState};
use std::collections::VecDeque;
use world::{EntityId, PlayerId, World};

/// How many times its own step something may push a loose thing in one tick.
const PUSHES: u32 = 3;
/// How many of them can be in each other's way.
const MAX_PUSHED: usize = 6;
/// In metres, between things that were in each other.
const APART: f32 = 0.001;
/// How far one of them goes up at once.
const MOST_UP: f32 = 0.2;

/// Ticks for which snapshots repeat that a button was pressed.
const PRESS_REPEATED: u32 = 20;

/// No world has so many entities.
const NO_ENTITY: EntityId = EntityId::from_bits(u64::MAX);

/// Doors, lifts and other entities with shapes: moves them as their logic says,
/// and chooses what players have to be told about them.
pub struct Movers {
    list: Vec<Mover>,
    /// The ones in `list` that have moved, in the order to send them. New
    /// motions go first, and the others take turns, because packets get lost and
    /// players join.
    queue: VecDeque<usize>,
}

struct Mover {
    entity: EntityId,
    /// Position in `Map::movers`.
    index: usize,
    motion: Motion,
    /// `Motion::gone` while it is hidden.
    place: Vec3,
    /// Its entity was removed.
    is_gone: bool,
    /// Someone carried it when it was last told.
    is_carried: bool,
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
            Some(Mover {
                entity,
                index: world.body(entity).ok()?.mover,
                motion: Motion::default(),
                place: Vec3::ZERO,
                is_gone: false,
                is_carried: false,
            })
        };
        Self {
            list: world.ids().filter_map(mover).collect(),
            queue: VecDeque::new(),
        }
    }

    /// After the world was restored, whose entities have other ids. What the save lacks
    /// is gone.
    pub fn restore(&mut self, world: &World) {
        for mover in &mut self.list {
            mover.entity = world.entity_of(mover.index).unwrap_or(NO_ENTITY);
            let body = world.body(mover.entity).ok().filter(|body| body.is_there);
            let motion = body.map_or(Motion::gone(), |body| body.motion);
            mover.place = motion.at(world.tick());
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
        let before: Vec<Vec3> = loose.iter().map(|i| self.list[*i].place).collect();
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
            let breaks =
                mover.place != Motion::gone().end() && world.broken().contains(&mover.entity);
            let broken = breaks.then(|| Motion::broken(mover.place, tick));
            let motion = if let Ok(body) = world.body_mut(mover.entity) {
                let gone = Motion::gone();
                let to = body.motion.at(tick);
                let jumped = std::mem::take(&mut body.jumped) || body.motion.path().is_none();
                let appears = mover.place == gone.end() || jumped;
                body.blocked = false;
                if body.carried_by.is_some() {
                    // Clients put it in front of whoever carries it.
                    mover.place = gone.end();
                    physics.place_mover(mover.index, mover.place);
                    body.is_there = false;
                    // So its place is no news, which would keep others waiting.
                    mover.motion = body.motion;
                    mover.is_carried = true;
                    if !self.queue.contains(&i) {
                        self.queue.push_back(i);
                    }
                    continue;
                }
                if body.hidden || (to != mover.place && appears) {
                    let is_free = !body.hidden && {
                        physics.place_mover(mover.index, to);
                        !is_anyone_inside(&body.bounds, to, physics, players)
                    };
                    mover.place = if is_free { to } else { gone.end() };
                    physics.place_mover(mover.index, mover.place);
                    body.is_there = is_free;
                    if is_free {
                        body.motion
                    } else if mover.motion.broke().is_some() {
                        // Whoever hears of it late still sees the pieces.
                        mover.motion
                    } else {
                        broken.unwrap_or(gone)
                    }
                } else {
                    let (index, from, pushes) = (mover.index, mover.place, !body.loose);
                    let mut blocked = to != from && !physics.move_mover(index, to, players);
                    if to != from && pushes && !blocked && !loose.is_empty() {
                        let mut around = Around {
                            loose: &loose,
                            world,
                            physics,
                            players,
                        };
                        blocked = !self.push(i, to - from, &mut around);
                        if blocked {
                            physics.move_mover(index, from, players);
                        }
                    }
                    let mover = &mut self.list[i];
                    let body = world.body_mut(mover.entity).expect("it was just there");
                    body.blocked = blocked;
                    if body.blocked {
                        body.motion = Motion::still(mover.place);
                    } else {
                        mover.place = to;
                    }
                    body.motion
                }
            } else if mover.is_gone {
                continue;
            } else {
                // The entity was removed, and its shapes with it.
                mover.is_gone = true;
                mover.place = Motion::gone().end();
                physics.place_mover(mover.index, mover.place);
                broken.unwrap_or(Motion::gone())
            };
            self.tell(i, motion);
        }
        // From what clients hear, so that they calculate the same.
        for mover in &self.list {
            let before = mover.motion.at(tick.saturating_sub(1));
            physics.set_before(mover.index, before, TICK_SECONDS);
        }
    }

    /// Sends a motion next, if it is a new one or nobody carries the mover any more.
    fn tell(&mut self, i: usize, motion: Motion) {
        let was_carried = std::mem::take(&mut self.list[i].is_carried);
        if was_carried || motion != self.list[i].motion {
            self.list[i].motion = motion;
            self.queue.retain(|other| *other != i);
            self.queue.push_front(i);
        }
    }

    /// Loose things that all moved at once can be in each other now. The higher one
    /// gives way, or else both go back to where they were `before`.
    fn separate(&mut self, before: &[Vec3], around: &mut Around) {
        let gone = Motion::gone().end();
        let loose = around.loose;
        let has_moved = |list: &[Mover], n: usize| list[loose[n]].place != before[n];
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
                let places = [self.list[a].place, self.list[b].place];
                if places == [before[n], before[m]] || places.contains(&gone) {
                    continue;
                }
                let bounds = |i: usize| {
                    let mover = &self.list[i];
                    let Bounds { min, max } = around.world.body(mover.entity).ok()?.bounds;
                    Some((min + mover.place, max + mover.place))
                };
                let (Some(one), Some(other)) = (bounds(a), bounds(b)) else {
                    continue;
                };
                let is_near = one.0.cmplt(other.1).all() && other.0.cmplt(one.1).all();
                let index = |i: usize| self.list[i].index;
                if !is_near || !around.physics.is_in_mover(index(a), index(b)) {
                    continue;
                }
                let (low, high, up) = match one.0.z < other.0.z {
                    true => (a, b, one.1.z - other.0.z),
                    false => (b, a, other.1.z - one.0.z),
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
    fn go_back(&mut self, i: usize, place: Vec3, around: &mut Around) {
        let (index, entity) = (self.list[i].index, self.list[i].entity);
        if place == Motion::gone().end() || !around.physics.move_mover(index, place, around.players)
        {
            return;
        }
        self.list[i].place = place;
        if let Ok(body) = around.world.body_mut(entity) {
            body.motion = Motion::still(place);
        }
        self.tell(i, Motion::still(place));
    }

    /// Takes along the loose things that a mover has just moved into. Returns false
    /// if one of them has no room.
    fn push(&mut self, pusher: usize, by: Vec3, around: &mut Around) -> bool {
        let index = self.list[pusher].index;
        for &i in around.loose {
            for n in 0.. {
                let mover = &self.list[i];
                let is_there = mover.place != Motion::gone().end();
                if !is_there || !around.physics.is_in_mover(index, mover.index) {
                    break;
                }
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
            place,
            entity,
            ..
        } = self.list[i];
        for left in (0..=more).rev() {
            let hit = around.physics.sweep_mover(index, place, by, Some(pusher));
            let Some(hit) = hit else { break };
            let is_next = |j: &usize| Some(self.list[*j].index) == hit.mover;
            let Some(next) = around.loose.iter().copied().find(is_next) else {
                return false;
            };
            if left == 0 || !self.shift(next, by, index, around, left - 1) {
                return false;
            }
        }
        let to = place + by;
        if !around.physics.move_mover(index, to, around.players) {
            return false;
        }
        self.list[i].place = to;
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

    /// How far something with this position in `Map::movers` is from where the map
    /// puts it.
    pub fn place(&self, index: usize) -> Option<Vec3> {
        let mover = self.list.iter().find(|mover| mover.index == index)?;
        Some(mover.place)
    }

    /// The entities that still have shapes, and the box around them now.
    pub fn places<'a>(&'a self, world: &'a World) -> impl Iterator<Item = (EntityId, Bounds)> + 'a {
        self.list.iter().filter_map(|mover| {
            let Bounds { min, max } = world.body(mover.entity).ok()?.bounds;
            let bounds = Bounds {
                min: min + mover.place,
                max: max + mover.place,
            };
            Some((mover.entity, bounds))
        })
    }

    /// What players carry, for each with their id.
    pub fn carried<'a>(&'a self, world: &'a World) -> impl Iterator<Item = (u16, PlayerId)> + 'a {
        self.list.iter().filter_map(|mover| {
            let by = world.body(mover.entity).ok()?.carried_by?;
            Some((mover.index as u16, by))
        })
    }

    /// What to tell every player next.
    pub fn news(&mut self, tick: u32) -> Vec<(u16, Motion)> {
        let count = self.queue.len().min(MAX_MOTIONS);
        self.queue.rotate_left(count);
        let sent = self.queue.iter().skip(self.queue.len() - count);
        sent.map(|i| &self.list[*i])
            .map(|mover| (mover.index as u16, mover.motion.since(tick)))
            .collect()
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

/// Whether shapes with this box around them, which have just been put at `place`,
/// would trap a player.
fn is_anyone_inside(
    shapes: &Bounds,
    place: Vec3,
    physics: &dyn Physics,
    players: &[&mut PlayerState],
) -> bool {
    let near = Bounds {
        min: shapes.min + place,
        max: shapes.max + place,
    };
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
