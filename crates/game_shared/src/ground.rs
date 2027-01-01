// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is below the feet of players, for their poses.

use animations::{Ground, Surface};
use glam::{Mat4, Vec3};
use physics_api::{Physics, Pose};

/// The shapes of a map. Players are not among them.
pub struct MapGround<'a> {
    physics: &'a dyn Physics,
    /// Where each mover is for the physics, and where it is shown.
    movers: Vec<(Pose, Pose)>,
}

impl<'a> MapGround<'a> {
    /// With all movers where the physics has them.
    pub fn new(physics: &'a dyn Physics) -> Self {
        let movers = Vec::new();
        Self { physics, movers }
    }

    /// The same between two ticks, when the movers are shown somewhere else. Both lists are
    /// in the order of `Map::movers`.
    pub fn shown(physics: &'a dyn Physics, movers: Vec<Pose>, shown: Vec<Pose>) -> Self {
        let movers = movers.into_iter().zip(shown).collect();
        Self { physics, movers }
    }
}

impl Ground for MapGround<'_> {
    fn below(&self, from: Vec3, down: f32) -> Option<Surface> {
        let by = Vec3::NEG_Z * down;
        let contact = self.physics.trace(from, by)?;
        // It starts inside something.
        if contact.normal == Vec3::ZERO {
            return None;
        }
        let place = from + by * contact.share;
        let moved = contact.mover.and_then(|mover| self.movers.get(mover));
        let place = match moved {
            Some((before, now)) if !before.is_gone() && !now.is_gone() => before.carry(*now, place),
            _ => place,
        };
        let normal = contact.normal;
        Some(Surface { place, normal })
    }
}

/// Seen from a model that stands upright somewhere.
pub(crate) struct Within<'a> {
    pub ground: &'a dyn Ground,
    pub place: Mat4,
}

impl Ground for Within<'_> {
    fn below(&self, from: Vec3, down: f32) -> Option<Surface> {
        let found = self.ground.below(self.place.transform_point3(from), down)?;
        let back = self.place.inverse();
        Some(Surface {
            place: back.transform_point3(found.place),
            normal: back.transform_vector3(found.normal),
        })
    }
}
