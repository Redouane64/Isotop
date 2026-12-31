// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, PlayerId, World};
use glam::Vec3;
use physics_api::{Bounds, Physics, PlayerState, Wet};
use std::cell::{Ref, RefCell};
use std::rc::Rc;

/// The program that runs the world moves things with the same physics.
pub type SharedPhysics = Rc<RefCell<Box<dyn Physics>>>;

/// What a line hits first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub place: Vec3,
    /// Out of the surface, with a length of 1.
    pub normal: Vec3,
    /// Neither this nor a player for what belongs to the map itself, and for an
    /// entity that was removed in this step.
    pub entity: Option<EntityId>,
    pub player: Option<PlayerId>,
}

impl World {
    /// Without one, lines only hit players.
    pub fn set_physics(&mut self, physics: SharedPhysics) {
        self.physics = Some(physics);
    }

    /// How a player is in water. Without physics, nobody is.
    pub fn wet(&self, player: &PlayerState) -> Option<Wet> {
        self.physics.as_ref()?.borrow().wet(player)
    }

    /// What logic that moves shapes by itself asks. `None` without physics.
    pub fn physics(&self) -> Option<Ref<'_, Box<dyn Physics>>> {
        Some(self.physics.as_ref()?.borrow())
    }

    /// The entity with this position in `Map::movers`, unless it was removed.
    pub fn entity_of(&self, mover: usize) -> Option<EntityId> {
        let id = self.by_mover.get(&mover).copied();
        id.filter(|id| self.contains(*id))
    }

    /// Follows a straight line. It passes through whatever it starts in, so it can
    /// start inside an entity or a player. Everything is where it was after the
    /// last step.
    pub fn trace(&self, from: Vec3, to: Vec3) -> Option<Trace> {
        let by = to - from;
        let physics = self.physics.as_ref();
        let contact = physics.and_then(|physics| physics.borrow().trace(from, by));
        let mut first = contact.map(|contact| {
            let entity = contact.mover.and_then(|mover| self.by_mover.get(&mover));
            let trace = Trace {
                place: from + by * contact.share,
                normal: contact.normal,
                entity: entity.copied().filter(|id| self.contains(*id)),
                player: None,
            };
            (contact.share, trace)
        });
        for player in self.players() {
            let Some((share, normal)) = enter(&player.state.bounds(), from, by) else {
                continue;
            };
            if first.is_none_or(|(before, _)| share < before) {
                let trace = Trace {
                    place: from + by * share,
                    normal,
                    entity: None,
                    player: Some(player.id),
                };
                first = Some((share, trace));
            }
        }
        first.map(|(_, trace)| trace)
    }
}

/// How much of a line is before a box, and the side where it gets in. `None` if it
/// starts inside or misses the box.
pub(crate) fn enter(bounds: &Bounds, from: Vec3, by: Vec3) -> Option<(f32, Vec3)> {
    let (mut enter, mut leave, mut normal) = (f32::MIN, 1.0f32, Vec3::ZERO);
    for axis in 0..3 {
        let (min, max) = (bounds.min[axis] - from[axis], bounds.max[axis] - from[axis]);
        if by[axis] == 0.0 {
            if min >= 0.0 || max <= 0.0 {
                return None;
            }
            continue;
        }
        let (near, far) = match by[axis] > 0.0 {
            true => (min / by[axis], max / by[axis]),
            false => (max / by[axis], min / by[axis]),
        };
        if near > enter {
            enter = near;
            normal = Vec3::ZERO;
            normal[axis] = -by[axis].signum();
        }
        leave = leave.min(far);
    }
    (enter >= 0.0 && enter < leave).then_some((enter, normal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_gets_into_a_box_from_every_side() {
        let bounds = Bounds {
            min: Vec3::ZERO,
            max: Vec3::ONE,
        };
        let middle = Vec3::splat(0.5);
        for axis in Vec3::AXES {
            for side in [axis, -axis] {
                let from = middle + side * 2.0;
                assert_eq!(enter(&bounds, from, side * -3.0), Some((0.5, side)));
                assert_eq!(enter(&bounds, from, side * -1.0), None);
                assert_eq!(enter(&bounds, from, side), None);
                assert_eq!(enter(&bounds, middle, side * 3.0), None);
            }
        }
        let past = enter(&bounds, Vec3::new(-1.0, 0.5, 0.5), Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(past, None);
    }
}
