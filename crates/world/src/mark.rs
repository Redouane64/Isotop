// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Sound, World, is_name};
use glam::Vec3;
use std::f32::consts::TAU;

/// Marks in one step.
pub const MAX_MARKS_PER_STEP: usize = 32;

/// A flat picture placed on a surface for everyone to see. It changes nothing in
/// the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    picture: String,
    place: Vec3,
    normal: Vec3,
    size: f32,
    turn: f32,
    mover: Option<usize>,
}

impl Mark {
    /// Bytes in the name of its picture.
    pub const MAX_NAME: usize = 32;
    /// Smallest width and height, in metres.
    pub const MIN_SIZE: f32 = 0.02;
    /// Largest width and height, in metres.
    pub const MAX_SIZE: f32 = 20.0;
    /// Usual width and height, in metres.
    pub const DEFAULT_SIZE: f32 = 0.3;

    /// `place` and `normal` are in world space, or in the rest space of `mover` when
    /// it is `Some`. `turn` is in radians around `normal`. All values can come from a
    /// stranger.
    pub fn new(
        picture: &str,
        place: Vec3,
        normal: Vec3,
        size: f32,
        turn: f32,
        mover: Option<usize>,
    ) -> Result<Self, String> {
        if !is_name(picture, Self::MAX_NAME) {
            return Err(format!(
                "the name of a picture has up to {} small letters, digits, - and _",
                Self::MAX_NAME
            ));
        }
        // False for what is not a number.
        if !place.abs().cmple(Vec3::splat(Sound::MAX_PLACE)).all() {
            return Err("the place is too far from the map".into());
        }
        // One that is 1 long stays the same to the last bit, however often it is sent.
        let normal = match normal.is_normalized() {
            true => normal,
            // Divided first, because the length of a tiny one is not exact.
            false => (normal / normal.abs().max_element())
                .try_normalize()
                .ok_or("the surface direction points nowhere")?,
        };
        if !(Self::MIN_SIZE..=Self::MAX_SIZE).contains(&size) {
            return Err(format!(
                "the size is from {} to {} metres",
                Self::MIN_SIZE,
                Self::MAX_SIZE
            ));
        }
        if !turn.is_finite() {
            return Err("the turn is not a number".into());
        }
        if mover.is_some_and(|mover| mover > usize::from(u16::MAX)) {
            return Err("mover out of range".into());
        }
        // A little less than 0 is rounded up to a whole turn.
        let turn = match turn.rem_euclid(TAU) {
            turn if turn < TAU => turn,
            _ => 0.0,
        };
        Ok(Self {
            picture: picture.into(),
            place,
            normal,
            size,
            turn,
            mover,
        })
    }

    pub fn picture(&self) -> &str {
        &self.picture
    }

    /// In world space, or in the rest space of [`Self::mover`].
    pub fn place(&self) -> Vec3 {
        self.place
    }

    /// Out of the surface, with a length of 1. In the same space as [`Self::place`].
    pub fn normal(&self) -> Vec3 {
        self.normal
    }

    /// Width and height, in metres.
    pub fn size(&self) -> f32 {
        self.size
    }

    /// Radians around [`Self::normal`], from 0 to `TAU`.
    pub fn turn(&self) -> f32 {
        self.turn
    }

    /// Position in `Map::movers`, if it moves with an entity.
    pub fn mover(&self) -> Option<usize> {
        self.mover
    }
}

impl World {
    /// Shows a mark to everyone. After [`MAX_MARKS_PER_STEP`] in one step it does nothing.
    pub fn mark(&mut self, mark: Mark) {
        if self.marks.len() < MAX_MARKS_PER_STEP {
            self.marks.push(mark);
        }
    }

    /// Those placed since the last step began.
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// Places a mark at a world-space point and surface normal, converting into the
    /// rest space of `entity` if given so the mark moves with it.
    pub fn place_mark_on(
        &mut self,
        picture: &str,
        world_place: Vec3,
        world_normal: Vec3,
        size: f32,
        turn: f32,
        entity: Option<EntityId>,
    ) -> Result<(), String> {
        let (place, normal, mover) = match entity {
            Some(id) => {
                let body = self.body(id).map_err(|error| error.to_string())?;
                let pose = self.pose(id).map_err(|error| error.to_string())?;
                let local_place = pose.undo(world_place);
                let local_normal = pose.turn().inverse() * world_normal;
                (local_place, local_normal, Some(body.mover))
            }
            None => (world_place, world_normal, None),
        };
        let mark = Mark::new(picture, place, normal, size, turn, mover)?;
        self.mark(mark);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_validate_inputs_and_normalize() {
        let mark = Mark::new(
            "scorch_1",
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 3.0, 4.0),
            0.5,
            -1.0,
            Some(2),
        )
        .unwrap();
        assert_eq!(mark.picture(), "scorch_1");
        assert!(mark.normal().abs_diff_eq(Vec3::new(0.0, 0.6, 0.8), 1e-6));
        assert!((mark.turn() - (TAU - 1.0)).abs() < 1e-5);
        assert_eq!(mark.mover(), Some(2));

        let again = Mark::new("scorch_1", Vec3::ZERO, mark.normal(), 0.5, 0.0, None);
        assert_eq!(again.unwrap().normal(), mark.normal());

        let whole = Mark::new("ok", Vec3::ZERO, Vec3::Z, 0.5, -1e-12, None);
        assert_eq!(whole.unwrap().turn(), 0.0);

        let tiny = Mark::new("ok", Vec3::ZERO, Vec3::Z * 1e-21, 0.5, 0.0, None);
        assert_eq!(tiny.unwrap().normal(), Vec3::Z);

        for nowhere in [Vec3::NAN, Vec3::INFINITY] {
            assert!(Mark::new("ok", Vec3::ZERO, nowhere, 0.5, 0.0, None).is_err());
        }
        assert!(Mark::new("", Vec3::ZERO, Vec3::Z, 0.5, 0.0, None).is_err());
        assert!(Mark::new("../bad", Vec3::ZERO, Vec3::Z, 0.5, 0.0, None).is_err());
        assert!(Mark::new("BadName", Vec3::ZERO, Vec3::Z, 0.5, 0.0, None).is_err());
        assert!(Mark::new("ok", Vec3::ZERO, Vec3::ZERO, 0.5, 0.0, None).is_err());
        assert!(Mark::new("ok", Vec3::ZERO, Vec3::Z, 0.01, 0.0, None).is_err());
        assert!(Mark::new("ok", Vec3::ZERO, Vec3::Z, 21.0, 0.0, None).is_err());
        assert!(Mark::new("ok", Vec3::splat(f32::NAN), Vec3::Z, 0.5, 0.0, None).is_err());
        assert!(Mark::new("ok", Vec3::ZERO, Vec3::Z, 0.5, f32::INFINITY, None).is_err());
    }
}
