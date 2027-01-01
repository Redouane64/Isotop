// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the client and the server must agree on.

pub mod about;
pub mod gait;
mod ground;
pub mod health;
mod limp;
pub mod protocol;
pub mod seen;

pub use ground::MapGround;
pub use limp::{Limp, split};

use animations::{Acting, AnimationSet, Ground, Situation};
use assets::{Playing, Skeleton};
use glam::{Mat4, Vec3};
use std::f32::consts::FRAC_PI_2;
use std::hash::Hasher;
use std::sync::Arc;
use world::Item;

/// The server moves the world this many times a second, and a client sends one
/// command for each of them.
pub const TICKS_PER_SECOND: u32 = 60;
/// The server tells about the world after each of these.
pub const TICKS_PER_SNAPSHOT: u32 = 2;
pub const TICK_SECONDS: f32 = 1.0 / TICKS_PER_SECOND as f32;
/// How far back in time the server goes to where a player saw the others, in seconds.
pub const MAX_REWIND: f64 = 0.5;
/// How far from their eyes players can use things, in metres.
pub const USE_REACH: f32 = 2.0;
/// How far away the steps and other sounds in the animations of players can be heard, in
/// metres.
pub const STEP_RANGE: f32 = 14.0;
pub const DEFAULT_PORT: u16 = 27500;

/// When a tick was, in seconds.
pub fn tick_time(tick: u32) -> f64 {
    f64::from(tick) / f64::from(TICKS_PER_SECOND)
}

/// Another player at one moment, as shown on screen and as lines find them.
#[derive(Clone, Debug)]
pub struct Figure {
    pub position: Vec3,
    pub yaw: f32,
    /// How far up the player looks, in radians.
    pub pitch: f32,
    pub ducked: bool,
    /// Each covers those before it, while one fades into the next.
    pub animations: Vec<Playing>,
    /// What the player does on top of that, in the same way.
    pub acting: Vec<Acting>,
    /// What the player holds.
    pub item: Option<Item>,
    /// How the body lies while it is a ragdoll. Nothing else then moves it.
    pub limp: Option<Arc<Limp>>,
}

impl Figure {
    /// Arms and legs stay within this, seen from `position`, also in the middle
    /// of a jump, and with a foot on ground that is lower.
    pub const REACH: (Vec3, Vec3) = (Vec3::new(-1.0, -1.0, -0.9), Vec3::new(1.0, 1.0, 2.3));
    /// How far a thing that a player holds or that flies may reach from its origin, in
    /// metres.
    pub const ITEM_REACH: f32 = 1.0;

    /// Two corners of a box in the world that everything of it is in, except for what it
    /// holds.
    pub fn around(&self) -> (Vec3, Vec3) {
        match &self.limp {
            Some(limp) => (limp.position - Limp::REACH, limp.position + Limp::REACH),
            None => (self.position + Self::REACH.0, self.position + Self::REACH.1),
        }
    }

    /// Where the model of the player is. The bones in [`Self::pose`] are seen from there.
    pub fn place(&self) -> Mat4 {
        if let Some(limp) = &self.limp {
            return limp.place().matrix();
        }
        // The front of a model is -Y, and yaw 0 looks along +X.
        Mat4::from_translation(self.position) * Mat4::from_rotation_z(self.yaw + FRAC_PI_2)
    }

    /// How the bones of the model are. `ground` is what is below the player in the world.
    /// Without it, the feet are as the animations have them.
    pub fn pose(
        &self,
        set: &AnimationSet,
        skeleton: &Skeleton,
        ground: Option<&dyn Ground>,
    ) -> assets::Pose {
        if let Some(limp) = &self.limp {
            return limp.pose(skeleton);
        }
        let place = self.place();
        let ground = ground.map(|ground| ground::Within { ground, place });
        let situation = Situation {
            look: [0.0, self.pitch],
            ground: ground.as_ref().map(|ground| ground as &dyn Ground),
        };
        set.adjusted_pose(skeleton, &self.animations, &self.acting, situation)
    }
}

/// Tells two versions of a map apart. It protects from mistakes, not attacks.
/// Both kinds of line ends count as the same, because Git converts them.
pub fn checksum(map_file: &[u8]) -> u64 {
    let mut hasher = siphasher::sip::SipHasher13::new();
    let mut lines = map_file.split(|byte| *byte == b'\n').peekable();
    while let Some(line) = lines.next() {
        if lines.peek().is_some() {
            hasher.write(line.strip_suffix(b"\r").unwrap_or(line));
            hasher.write(b"\n");
        } else {
            hasher.write(line);
        }
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::checksum;

    #[test]
    fn a_checksum_ignores_only_the_kind_of_line_ends() {
        let map = checksum(b"a\n\nb\n");
        assert_eq!(map, checksum(b"a\r\n\r\nb\r\n"));
        for other in ["a\nb\n", "a\n\nb", "a\r\nb\r\n", "a\n\nb\n\r", "a\n\nc\n"] {
            assert_ne!(map, checksum(other.as_bytes()), "{other:?}");
        }
    }
}
