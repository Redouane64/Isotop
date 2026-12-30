// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::protocol::{MAX_MOTIONS, MAX_PRESSES};
use glam::Vec3;
use physics_api::{Bounds, Motion, Physics, PlayerState};
use std::collections::VecDeque;
use world::{EntityId, World};

/// Ticks for which snapshots repeat that a button was pressed.
const PRESS_REPEATED: u32 = 20;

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
            })
        };
        Self {
            list: world.ids().filter_map(mover).collect(),
            queue: VecDeque::new(),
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
        for (i, mover) in self.list.iter_mut().enumerate() {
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
                    body.blocked =
                        to != mover.place && !physics.move_mover(mover.index, to, players);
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
            if motion != mover.motion {
                mover.motion = motion;
                self.queue.retain(|other| *other != i);
                self.queue.push_front(i);
            }
        }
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
