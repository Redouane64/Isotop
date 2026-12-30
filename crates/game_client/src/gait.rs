// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which animation shows how a player moves, and how far it is.

use assets::{Clip, Playback, Playing};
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

/// How long an animation takes to become the next one, in seconds.
const FADE: f64 = 0.2;

/// Standing.
pub const IDLE: Playing = Playing {
    clip: Clip {
        name: "idle",
        repeats: true,
    },
    seconds: 0.0,
    share: 1.0,
};

/// An animation in docs/models.md with steps. In one round, each foot touches the
/// ground once, the same one first.
struct Steps {
    name: &'static str,
    seconds: f64,
    /// The speed it was made for, in metres a second.
    speed: f64,
}

impl Steps {
    const ALL: [Self; 3] = [
        Self::new("walk", 0.9, 1.33),
        Self::new("run", 0.6, 8.13),
        Self::new("crouch_walk", 0.6, 2.71),
    ];

    const fn new(name: &'static str, seconds: f64, speed: f64) -> Self {
        Self {
            name,
            seconds,
            speed,
        }
    }

    fn find(name: &str) -> Option<&'static Self> {
        Self::ALL.iter().find(|steps| steps.name == name)
    }

    /// How many metres one round of what is playing covers. `None` without steps.
    fn metres(playing: impl Iterator<Item = Playing>) -> Option<f64> {
        let (mut metres, mut whole) = (0.0, 0.0);
        for playing in playing {
            let share = f64::from(playing.share);
            // It covers this much of those before it.
            metres *= 1.0 - share;
            whole *= 1.0 - share;
            if let Some(steps) = Self::find(playing.clip.name) {
                metres += steps.seconds * steps.speed * share;
                whole += share;
            }
        }
        (whole > 0.0).then_some(metres / whole)
    }
}

/// The speed that `climb` was made for, in metres a second.
const CLIMBING: f64 = 1.67;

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
#[derive(Clone, Debug)]
pub(crate) struct Gait {
    footing: Footing,
    ducked: bool,
    /// All metres so far, less those backwards.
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
    /// Rounds of the steps so far, less those backwards. All animations with steps
    /// are at the same part of a round, so the feet of two that fade into each
    /// other touch the ground together. They stay where they touch it because
    /// this counts metres and not seconds.
    rounds: f64,
    playback: Playback,
    /// The two known places, in seconds.
    times: (f64, f64),
}

impl Gait {
    pub fn new(footing: Footing, ducked: bool, time: f64) -> Self {
        let mut new = Self {
            footing,
            ducked,
            way: 0.0,
            recent: [(0.0, time); 6],
            runs: false,
            fallen: 0.0,
            since: time,
            rounds: 0.0,
            playback: Playback::new(IDLE.clip, time, time),
            times: (time, time),
        };
        let (clip, second) = new.clip(time);
        new.playback = Playback::new(clip, second, time);
        new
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
        let metres = if footing == Footing::Ladder {
            by.z
        } else {
            let flat = by.with_z(0.0);
            // To the side is still forwards.
            let is_back = flat.dot(DVec3::new(cos, sin, 0.0)) < -0.5 * flat.length();
            flat.length() * if is_back { -1.0 } else { 1.0 }
        };
        let way = self.way + metres;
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
            rounds: self.rounds,
            playback: self.playback.clone(),
            times: (from, to),
        };
        next.runs = next.speed() >= if self.runs { STILL_RUNNING } else { RUNNING };
        next.animate(metres);
        next
    }

    /// Plays what fits, as fast as the player moves. `metres` are those since the
    /// last known place.
    fn animate(&mut self, metres: f64) {
        let (from, to) = self.times;
        let (clip, second) = self.clip(from);
        if clip != self.playback.clip() {
            self.playback.play(clip, second, FADE, from);
        }
        let speed = metres / (to - from).max(0.001);
        let (walking, climbing) = match self.footing {
            Footing::Ladder => (0.0, speed),
            Footing::Ground | Footing::Air => (speed, 0.0),
        };
        let playing = self.playback.at((from + to) / 2.0);
        // Rounds a second.
        let rate = Steps::metres(playing).map_or(0.0, |metres| walking / metres);
        self.rounds += rate * (to - from);
        set_speeds(&mut self.playback, from, rate, climbing);
    }

    /// What shows how the player moves, and the second where it starts at `time`.
    fn clip(&self, time: f64) -> (Clip, f64) {
        let stands = self.speed() < STILL;
        let name = match (self.footing, self.ducked) {
            (Footing::Ladder, _) => "climb",
            (Footing::Air, false) => "jump",
            (Footing::Air, true) => "crouch_idle",
            (Footing::Ground, true) if stands => "crouch_idle",
            (Footing::Ground, true) => "crouch_walk",
            (Footing::Ground, false) if stands => "idle",
            (Footing::Ground, false) if !self.runs => "walk",
            (Footing::Ground, false) => "run",
        };
        let second = match (name, Steps::find(name)) {
            (_, Some(steps)) => self.rounds * steps.seconds,
            ("climb", _) => 0.0,
            ("jump", _) => time - self.since,
            _ => time,
        };
        let repeats = name != "jump";
        (Clip { name, repeats }, second)
    }

    /// What to show at a time on the way to the known place. If the time is later,
    /// the player stands still there, but goes on breathing.
    pub fn playing(&self, time: f64) -> Vec<Playing> {
        let (from, to) = self.times;
        if time <= to {
            return self.playback.at(time.max(from)).collect();
        }
        let mut playback = self.playback.clone();
        set_speeds(&mut playback, to, 0.0, 0.0);
        playback.at(time).collect()
    }
}

/// `rate` is in rounds of the steps a second, and `climbing` in metres a second.
/// What doesn't depend on how fast the player moves plays at normal speed.
fn set_speeds(playback: &mut Playback, time: f64, rate: f64, climbing: f64) {
    playback.set_speeds(time, |clip| match (clip.name, Steps::find(clip.name)) {
        (_, Some(steps)) => rate * steps.seconds,
        ("climb", _) => climbing / CLIMBING,
        _ => 1.0,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(footing: Footing, ducked: bool, by: Vec3) -> Playing {
        let start = Gait::new(Footing::Ground, ducked, 5.0);
        let next = start.next(footing, ducked, by, 0.0, (5.0, 5.5));
        *next.playing(5.5).last().unwrap()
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
            assert_eq!(shown.clip.name, name);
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
            last = last.next(footing, false, by, 0.0, (from, to));
            last.playback.clip().name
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
    fn without_news_feet_stand_still_and_the_rest_goes_on() {
        // Climbs and then walks, so that both can be seen at once.
        let climbs = Gait::new(Footing::Ladder, false, 5.0);
        let by = Vec3::X * 0.1;
        let walks = climbs.next(Footing::Ground, false, by, 0.0, (5.0, 5.1));
        let (known, later) = (walks.playing(5.1), walks.playing(5.15));
        assert_eq!((known.len(), later.len()), (2, 2));
        for (known, later) in known.iter().zip(&later) {
            assert_eq!(known.seconds, later.seconds);
        }
        assert!(known[1].share < later[1].share);
        // The fade ends, and nobody walks on the spot.
        let [walk] = walks.playing(9.0)[..] else {
            panic!("only one is left");
        };
        assert_eq!((walk.clip.name, walk.seconds), ("walk", known[1].seconds));

        let stands = Gait::new(Footing::Ground, false, 5.0);
        assert_eq!(stands.playing(9.0)[0].seconds, 9.0);
    }

    /// Who walks and then runs has moved as far as the feet have, in every
    /// interval, and both animations are at the same part of a round.
    #[test]
    fn walking_and_running_keep_their_steps_together() {
        let mut last = Gait::new(Footing::Ground, false, 0.0);
        let mut both = 0;
        for i in 0..60 {
            let (from, to) = (f64::from(i) / 30.0, f64::from(i + 1) / 30.0);
            let speed = if i < 30 { 2.0 } else { 8.0 };
            let by = Vec3::X * speed / 30.0;
            last = last.next(Footing::Ground, false, by, 0.0, (from, to));
            let rounds = |time| -> Vec<f64> {
                let playing = last.playing(time).into_iter();
                let steps = playing.filter_map(|p| {
                    let steps = Steps::find(p.clip.name)?;
                    Some(p.seconds / steps.seconds)
                });
                steps.collect()
            };
            let (before, after) = (rounds(from), rounds(to));
            assert!(after.iter().all(|r| (r - after[0]).abs() < 1e-9));
            let metres = Steps::metres(last.playback.at((from + to) / 2.0)).unwrap();
            let way = (after.last().unwrap() - before.last().unwrap()) * metres;
            assert!((way - f64::from(by.x)).abs() < 1e-6, "{way} in {i}");
            both += usize::from(after.len() > 1 && i > 10);
        }
        assert!(both > 3, "{both}");
    }
}
