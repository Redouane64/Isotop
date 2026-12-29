// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which animation shows how a player moves, and how far it is.

use glam::{DVec3, Vec3};
use physics_api::{Bounds, Command, Physics, PlayerState};

/// Slower than this, in metres a second, a player stands still.
const STILL: f64 = 0.2;
/// From here on a player runs. Walking with the Shift key held is slower.
const RUNNING: f64 = 4.0;
/// Someone who runs does so until slower than this, not to change back and forth.
const STILL_RUNNING: f64 = 3.5;
/// Who falls less than this many metres takes a step down and doesn't jump.
const STEP_DOWN: f32 = 0.5;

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
    /// All metres so far, less those backwards. The feet stay where they touch
    /// the ground because it counts metres and not seconds.
    way: f64,
    /// `way` at the latest times in seconds, oldest first. The speed is measured
    /// over all of them: commands reach the server unevenly, so a runner can stand
    /// still in one snapshot and go twice as far in the next.
    recent: [(f64, f64); 6],
    runs: bool,
    /// Metres down since the ground was left, while that is only a step.
    fallen: f32,
    /// When the footing became what it is, in seconds.
    since: f64,
}

impl Gait {
    pub fn new(footing: Footing, ducked: bool, time: f64) -> Self {
        Self {
            footing,
            ducked,
            way: 0.0,
            recent: [(0.0, time); 6],
            runs: false,
            fallen: 0.0,
            since: time,
        }
    }

    /// Metres a second.
    fn speed(&self) -> f64 {
        let [(first, from), .., (last, to)] = self.recent;
        (last - first).abs() / (to - from).max(0.001)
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
        let left_ground = footing == Footing::Air && self.footing == Footing::Ground;
        let fallen = self.fallen - by.z;
        let steps_down = left_ground && by.z <= 0.0 && fallen < STEP_DOWN;
        let footing = if steps_down { Footing::Ground } else { footing };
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
        let way = self.way + way;
        let mut recent = self.recent;
        recent.rotate_left(1);
        recent[recent.len() - 1] = (way, to);
        let mut next = Self {
            footing,
            ducked,
            way,
            recent,
            runs: false,
            fallen: if steps_down { fallen } else { 0.0 },
            since: match footing == self.footing {
                true => self.since,
                false => from,
            },
        };
        next.runs = next.speed() >= if self.runs { STILL_RUNNING } else { RUNNING };
        next
    }

    /// `share` is how much of the way from `before` to here is done at `time`.
    pub fn animation(&self, before: &Self, share: f32, time: f64) -> Animation {
        let way = before.way + (self.way - before.way) * f64::from(share);
        let speed = self.speed();
        // With the speed that each was made for.
        let (name, seconds) = match (self.footing, self.ducked) {
            (Footing::Ladder, _) => ("climb", way / 1.67),
            (Footing::Air, false) => ("jump", time - self.since),
            (Footing::Air, true) => ("crouch_idle", time),
            (Footing::Ground, true) if speed < STILL => ("crouch_idle", time),
            (Footing::Ground, true) => ("crouch_walk", way / 2.71),
            (Footing::Ground, false) if speed < STILL => ("idle", time),
            (Footing::Ground, false) if !self.runs => ("walk", way / 1.33),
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

    /// The names after moving `by` in each thirtieth of a second.
    fn names(by: impl IntoIterator<Item = (Footing, Vec3)>) -> Vec<&'static str> {
        let mut last = Gait::new(Footing::Ground, false, 0.0);
        let times = (0..).map(|i| f64::from(i) / 30.0);
        let steps = by.into_iter().zip(times);
        let names = steps.map(|((footing, by), from)| {
            let to = from + 1.0 / 30.0;
            let next = last.next(footing, false, by, 0.0, (from, to));
            let shown = next.animation(&last, 1.0, to);
            last = next;
            shown.name
        });
        names.collect()
    }

    #[test]
    fn uneven_steps_do_not_change_the_animation() {
        // A player with twelve pictures a second sends commands in bunches.
        for (speed, name) in [(3.2, "walk"), (8.13, "run")] {
            let bunches = [5.0, 0.0, 5.0, 0.0, 0.0].into_iter().cycle().take(60);
            let by = bunches.map(|ticks| (Footing::Ground, Vec3::X * speed * ticks / 60.0));
            let names = names(by);
            assert!(names[6..].iter().all(|n| *n == name), "{names:?}");
        }
        // Along a wall, someone can be about as fast as a runner has to be.
        let speeds = [4.2, 3.7].into_iter().cycle().take(60);
        let names = names(speeds.map(|speed| (Footing::Ground, Vec3::X * speed / 30.0)));
        assert!(names[6..].iter().all(|n| *n == "run"), "{names:?}");
    }

    #[test]
    fn a_step_down_is_no_jump() {
        use Footing::*;
        let on = |footing, z| (footing, Vec3::new(0.1, 0.0, z));
        let stairs = [on(Ground, 0.0), on(Air, -0.05), on(Air, -0.15)].repeat(5);
        assert!(!names(stairs).contains(&"jump"));
        let fall = [on(Ground, 0.0), on(Air, -0.2), on(Air, -0.4), on(Air, -0.6)];
        assert_eq!(names(fall)[1..], ["walk", "jump", "jump"]);
        assert_eq!(names([on(Ground, 0.0), on(Air, 0.1)])[1], "jump");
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
