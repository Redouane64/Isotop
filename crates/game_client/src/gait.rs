// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which animation shows how a player moves, and how far it is.

use glam::{DVec3, Vec3};
use physics_api::{Bounds, Command, Physics, PlayerState};

/// Slower than this, in metres a second, a player stands still.
const STILL: f64 = 0.2;
/// From here on a player runs. Walking with the Shift key held is slower.
const RUNNING: f64 = 4.0;

/// A moment of one of the animations in docs/models.md.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Animation {
    pub name: &'static str,
    /// Since its start. Less than 0 for someone who walks backwards.
    pub seconds: f64,
    /// Whether it starts again after its end.
    pub repeats: bool,
}

impl Animation {
    /// Standing.
    pub const IDLE: Self = Self {
        name: "idle",
        seconds: 0.0,
        repeats: true,
    };

    /// The second to show of an animation that takes `length`.
    pub fn at(&self, length: f32) -> f32 {
        let length = f64::from(length);
        match self.repeats && length > 0.0 {
            true => self.seconds.rem_euclid(length) as f32,
            false => self.seconds as f32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Footing {
    Ground,
    Ladder,
    Air,
}

impl Footing {
    /// Servers don't send it, so this lets the player go for a moment.
    pub fn find(physics: &dyn Physics, at: Vec3, ducked: bool, others: &[Bounds]) -> Self {
        let mut player = PlayerState {
            ducked,
            ..PlayerState::at(at)
        };
        let still = Command {
            duck: ducked,
            ..Default::default()
        };
        physics.move_player(&mut player, &still, others, 0.001);
        match player.on_ground {
            true => Self::Ground,
            false if player.velocity.z < 0.0 => Self::Air,
            false => Self::Ladder,
        }
    }
}

/// How a player got from one known place to the next.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gait {
    footing: Footing,
    ducked: bool,
    /// Metres a second.
    speed: f64,
    /// All metres so far, less those backwards. The feet stay where they touch
    /// the ground because it counts metres and not seconds.
    way: f64,
    /// When the footing became what it is, in seconds.
    since: f64,
}

impl Gait {
    pub fn new(footing: Footing, ducked: bool, time: f64) -> Self {
        Self {
            footing,
            ducked,
            speed: 0.0,
            way: 0.0,
            since: time,
        }
    }

    /// The next one, after moving `by` between two times. `yaw` is where the
    /// player looks.
    pub fn next(
        &self,
        footing: Footing,
        ducked: bool,
        by: Vec3,
        yaw: f32,
        (from, to): (f64, f64),
    ) -> Self {
        let by = by.as_dvec3();
        let (sin, cos) = f64::from(yaw).sin_cos();
        let way = if footing == Footing::Ladder {
            by.z
        } else {
            let flat = by.with_z(0.0);
            // To the side is still forwards.
            let is_back = flat.dot(DVec3::new(cos, sin, 0.0)) < -0.5 * flat.length();
            flat.length() * if is_back { -1.0 } else { 1.0 }
        };
        Self {
            footing,
            ducked,
            speed: way.abs() / (to - from).max(0.001),
            way: self.way + way,
            since: match footing == self.footing {
                true => self.since,
                false => from,
            },
        }
    }

    /// `share` is how much of the way from `before` to here is done at `time`.
    pub fn animation(&self, before: &Self, share: f32, time: f64) -> Animation {
        let way = before.way + (self.way - before.way) * f64::from(share);
        // With the speed that each was made for.
        let (name, seconds) = match (self.footing, self.ducked) {
            (Footing::Ladder, _) => ("climb", way / 1.67),
            (Footing::Air, false) => ("jump", time - self.since),
            (Footing::Air, true) => ("crouch_idle", time),
            (Footing::Ground, true) if self.speed < STILL => ("crouch_idle", time),
            (Footing::Ground, true) => ("crouch_walk", way / 2.71),
            (Footing::Ground, false) if self.speed < STILL => ("idle", time),
            (Footing::Ground, false) if self.speed < RUNNING => ("walk", way / 1.33),
            (Footing::Ground, false) => ("run", way / 8.13),
        };
        Animation {
            name,
            seconds,
            repeats: name != "jump",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(footing: Footing, ducked: bool, by: Vec3) -> Animation {
        let start = Gait::new(Footing::Ground, ducked, 5.0);
        let next = start.next(footing, ducked, by, 0.0, (5.0, 5.5));
        next.animation(&start, 1.0, 5.5)
    }

    #[test]
    fn each_way_to_move_has_its_animation() {
        use Footing::*;
        for (footing, ducked, by, name, seconds) in [
            (Ground, false, Vec3::ZERO, "idle", 5.5),
            (Ground, false, Vec3::X * 1.33, "walk", 1.0),
            (Ground, false, Vec3::Y * 1.33, "walk", 1.0),
            (Ground, false, Vec3::X * -1.33, "walk", -1.0),
            (Ground, false, Vec3::X * 4.065, "run", 0.5),
            (Ground, true, Vec3::ZERO, "crouch_idle", 5.5),
            (Ground, true, Vec3::X * 1.355, "crouch_walk", 0.5),
            (Air, false, Vec3::new(1.0, 0.0, 0.5), "jump", 0.5),
            (Ladder, false, Vec3::Z * 0.835, "climb", 0.5),
            (Ladder, false, Vec3::Z * -0.835, "climb", -0.5),
        ] {
            let shown = moved(footing, ducked, by);
            assert_eq!(shown.name, name);
            assert!((shown.seconds - seconds).abs() < 1e-6, "{shown:?}");
        }
    }

    #[test]
    fn only_what_repeats_starts_again() {
        let walk = moved(Footing::Ground, false, Vec3::X * -0.133);
        assert!((walk.at(0.9) - 0.8).abs() < 1e-6);
        assert_eq!(walk.at(0.0), -0.1);
        let jump = moved(Footing::Air, false, Vec3::Z);
        assert_eq!(jump.at(0.2), 0.5);
    }
}
