// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which animation shows how a player moves, and how far it is.

use animations::AnimationSet;
use assets::{Clip, Playback, Playing};
use glam::{DVec3, Vec3};
use physics_api::{Bounds, Command, Physics, PlayerState};

use crate::TICKS_PER_SECOND;
use std::sync::Arc;

/// Slower than this, in metres a second, a player stands still.
const STILL: f64 = 0.2;
/// From here on a player runs. Walking with the Shift key held is slower.
const RUNNING: f64 = 4.0;
/// Someone who runs does so until slower than this, not to change back and forth.
const STILL_RUNNING: f64 = 3.5;
/// Who falls less than this many metres takes a step down and doesn't jump.
const STEP_DOWN: f32 = 0.5;

/// Standing.
pub const IDLE: Playing = Playing {
    clip: Clip {
        name: "idle",
        repeats: true,
    },
    seconds: 0.0,
    share: 1.0,
};

/// The animations with steps. In one round, each foot touches the ground once, the
/// same one first.
const STEPS: [&str; 3] = ["walk", "run", "crouch_walk"];

/// How long one round of an animation with steps takes, in seconds.
fn round_seconds(set: &AnimationSet, name: &str) -> Option<f64> {
    STEPS.contains(&name).then(|| set.way(name).seconds)
}

/// How many metres one round of what is playing covers. `None` without steps.
fn round_metres(set: &AnimationSet, playing: impl Iterator<Item = Playing>) -> Option<f64> {
    let (mut metres, mut whole) = (0.0, 0.0);
    for playing in playing {
        let share = f64::from(playing.share);
        // It covers this much of those before it.
        metres *= 1.0 - share;
        whole *= 1.0 - share;
        if STEPS.contains(&playing.clip.name) {
            let steps = set.way(playing.clip.name);
            metres += steps.seconds * steps.speed * share;
            whole += share;
        }
    }
    (whole > 0.0).then_some(metres / whole)
}

/// Swimmers move their arms and legs as if they climbed, but get further with it,
/// in metres a round.
const SWIM_METRES: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Footing {
    Ground,
    Ladder,
    Water,
    Air,
}

impl Footing {
    /// Whoever is not on the ground can be on a ladder, which only the physics
    /// knows, so this lets the player go for a moment.
    pub fn find(physics: &dyn Physics, state: &PlayerState, others: &[Bounds]) -> Self {
        if state.on_ground {
            return Self::Ground;
        }
        if physics.wet(state).is_some_and(|wet| wet.swims) {
            return Self::Water;
        }
        let ducked = state.ducked;
        let mut player = PlayerState {
            ducked,
            ..PlayerState::at(state.position)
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

/// The animations that players have.
const CLIPS: [Clip; 7] = [
    IDLE.clip,
    clip("walk"),
    clip("run"),
    clip("crouch_idle"),
    clip("crouch_walk"),
    Clip {
        name: "jump",
        repeats: false,
    },
    clip("climb"),
];

const fn clip(name: &'static str) -> Clip {
    Clip {
        name,
        repeats: true,
    }
}

/// What the server decided about the animation of a player, for those who only
/// see where the player is. Whoever missed some of these agrees again with the
/// next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stride {
    /// Position in `CLIPS`.
    clip: u8,
    /// Ticks since it started, up to `MAX_BEGUN`, which is longer than a fade.
    begun: u8,
    /// Ticks since the player got to the ground, onto the ladder or into the
    /// air, up to the most that fits, which is longer than a jump.
    landed: u8,
    /// The part of a round of the steps, or up a ladder, in 65,536ths.
    round: u16,
}

impl Stride {
    const MAX_BEGUN: u8 = 31;

    pub(crate) fn to_bytes(self) -> [u8; 4] {
        let [low, high] = self.round.to_le_bytes();
        [self.clip | self.begun << 3, self.landed, low, high]
    }

    /// `None` if there is no such animation.
    pub(crate) fn from_bytes([first, landed, low, high]: [u8; 4]) -> Option<Self> {
        let clip = first & 7;
        (usize::from(clip) < CLIPS.len()).then_some(Self {
            clip,
            begun: first >> 3,
            landed,
            round: u16::from_le_bytes([low, high]),
        })
    }
}

fn ticks(seconds: f64) -> f64 {
    (seconds * f64::from(TICKS_PER_SECOND)).round()
}

/// The animations of a player on the way from one known place to the next. All
/// times are in seconds.
#[derive(Clone, Debug)]
pub struct Animations {
    set: Arc<AnimationSet>,
    playback: Playback,
    /// When the last animation started.
    begun: f64,
    /// When the footing became what it is.
    landed: f64,
    /// Rounds of the steps so far, less those backwards. All animations with steps
    /// are at the same part of a round, so the feet of two that fade into each
    /// other touch the ground together. They stay where they touch it because
    /// this counts metres and not seconds. A round of `climb` counts as well.
    rounds: f64,
    /// The two known places.
    times: (f64, f64),
}

impl Animations {
    /// What a stride says about a player who was not seen before.
    pub fn new(set: &Arc<AnimationSet>, stride: Stride, time: f64) -> Self {
        let ago = |ticks: u8| time - f64::from(ticks) / f64::from(TICKS_PER_SECOND);
        let clip = CLIPS[usize::from(stride.clip)];
        let rounds = f64::from(stride.round) / ROUND;
        Self::start(set, clip, ago(stride.landed), rounds, time)
    }

    fn start(set: &Arc<AnimationSet>, clip: Clip, landed: f64, rounds: f64, time: f64) -> Self {
        let mut new = Self {
            set: Arc::clone(set),
            playback: Playback::new(clip, 0.0, time),
            begun: time,
            landed,
            rounds,
            times: (time, time),
        };
        new.playback = Playback::new(clip, new.second(clip, time), time);
        new
    }

    /// The model changed, and with it how long everything takes. What plays goes on at
    /// the same step.
    pub fn use_set(&mut self, set: &Arc<AnimationSet>) {
        let time = self.times.1;
        let clip = self.playback.clip();
        *self = Self::start(set, clip, self.landed, self.rounds, time);
    }

    /// The next one, up to `time`, when the server decided on `stride`.
    pub fn next(&self, stride: Stride, time: f64) -> Self {
        let ago = |ticks: u8| time - f64::from(ticks) / f64::from(TICKS_PER_SECOND);
        let mut next = self.clone();
        next.times = (self.times.1, time);
        next.landed = ago(stride.landed);
        next.play(CLIPS[usize::from(stride.clip)], ago(stride.begun));
        // Nobody gets half a round further from one snapshot to the next.
        let change = f64::from(stride.round) / ROUND - self.rounds;
        next.step(change - change.round());
        next
    }

    /// Fades into an animation from `begun` on, unless it plays already.
    fn play(&mut self, clip: Clip, begun: f64) {
        if clip != self.playback.clip() {
            let from = self.times.0;
            // Where `step` expects it at the start of the way.
            let second = self.second(clip, from) + begun - from;
            let fade = self.set.fade(self.playback.clip().name, clip.name);
            self.playback.play(clip, second, fade, begun);
            self.begun = begun;
        }
    }

    /// How far an animation that starts now has to be.
    fn second(&self, clip: Clip, time: f64) -> f64 {
        match (clip.name, round_seconds(&self.set, clip.name)) {
            (_, Some(seconds)) => self.rounds * seconds,
            ("climb", _) => self.rounds * self.set.way("climb").seconds,
            ("jump", _) => time - self.landed,
            _ => time,
        }
    }

    /// Goes this many rounds further on the way.
    fn step(&mut self, rounds: f64) {
        let (from, to) = self.times;
        self.rounds += rounds;
        self.set_speeds(from, rounds / (to - from).max(0.001));
    }

    /// `rate` is in rounds a second, and only for the steps or only for `climb`.
    /// What doesn't depend on how fast the player moves plays at normal speed.
    fn set_speeds(&mut self, time: f64, rate: f64) {
        let climbs = self.playback.clip().name == "climb";
        let (steps_rate, climb_rate) = if climbs { (0.0, rate) } else { (rate, 0.0) };
        let set = &self.set;
        self.playback.set_speeds(time, |clip| {
            match (clip.name, round_seconds(set, clip.name)) {
                (_, Some(seconds)) => steps_rate * seconds,
                ("climb", _) => climb_rate * set.way("climb").seconds,
                _ => 1.0,
            }
        });
    }

    /// The sounds of what happens on the way to the known place, and when. Of several
    /// animations that fade into each other, only the one that can be seen best counts.
    /// No moment belongs to two ways, so calling this once for each finds all of them
    /// once.
    pub fn events(&self) -> Vec<(f64, &str)> {
        let (start, end) = self.times;
        let mut found = Vec::new();
        for (clip, [from, to], is_best) in self.playback.ways(start, end) {
            let shown = self.set.way(clip.name);
            let length = if clip.repeats { shown.seconds } else { 0.0 };
            for event in shown.events() {
                for second in animations::times(event.at, length, from, to) {
                    let share = ((second - from) / (to - from)).clamp(0.0, 1.0);
                    if is_best(share) {
                        found.push((start + (end - start) * share, event.sound.as_str()));
                    }
                }
            }
        }
        found
    }

    /// What to show at a time on the way to the known place. If the time is later,
    /// the player stands still there, but goes on breathing.
    pub fn playing(&self, time: f64) -> Vec<Playing> {
        let (from, to) = self.times;
        if time <= to {
            return self.playback.at(time.max(from)).collect();
        }
        let mut stopped = self.clone();
        stopped.set_speeds(to, 0.0);
        stopped.playback.at(time).collect()
    }
}

/// How a player got from one known place to the next, and which animation that
/// makes. The server decides it for everyone, and each client for its own player.
#[derive(Clone, Debug)]
pub struct Gait {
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
    animations: Animations,
}

impl Gait {
    pub fn new(set: &Arc<AnimationSet>, footing: Footing, ducked: bool, time: f64) -> Self {
        let mut new = Self {
            footing,
            ducked,
            way: 0.0,
            recent: [(0.0, time); 6],
            runs: false,
            fallen: 0.0,
            animations: Animations::start(set, IDLE.clip, time, 0.0, time),
        };
        new.animations = Animations::start(set, new.clip(), time, 0.0, time);
        new
    }

    /// Metres a second.
    fn speed(&self) -> f64 {
        let [(first, from), .., (last, to)] = self.recent;
        (last - first).abs() / (to - from).max(0.001)
    }

    /// The next one, after moving `by` until `to`. `yaw` is where the player
    /// looks.
    pub fn next(&self, footing: Footing, ducked: bool, by: Vec3, yaw: f32, to: f64) -> Self {
        let from = self.animations.times.1;
        let left_ground = footing == Footing::Air && self.footing == Footing::Ground;
        let fallen = self.fallen - by.z;
        let steps_down = left_ground && by.z <= 0.0 && fallen < STEP_DOWN;
        let footing = if steps_down { Footing::Ground } else { footing };
        let by = by.as_dvec3();
        let (sin, cos) = f64::from(yaw).sin_cos();
        let metres = if footing == Footing::Ladder {
            by.z
        } else {
            let swims = footing == Footing::Water;
            let flat = if swims { by } else { by.with_z(0.0) };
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
            animations: self.animations.clone(),
        };
        next.runs = next.speed() >= if self.runs { STILL_RUNNING } else { RUNNING };
        next.animations.times = (from, to);
        if footing != self.footing {
            next.animations.landed = from;
        }
        next.animations.play(next.clip(), from);
        let round = match footing {
            Footing::Ladder => {
                let climb = next.animations.set.way("climb");
                Some(climb.seconds * climb.speed)
            }
            Footing::Water => Some(SWIM_METRES),
            Footing::Ground | Footing::Air => {
                let animations = &next.animations;
                let playing = animations.playback.at((from + to) / 2.0);
                round_metres(&animations.set, playing)
            }
        };
        next.animations
            .step(round.map_or(0.0, |round| metres / round));
        next
    }

    /// What shows how the player moves.
    fn clip(&self) -> Clip {
        let stands = self.speed() < STILL;
        let name = match (self.footing, self.ducked) {
            (Footing::Ladder | Footing::Water, _) => "climb",
            (Footing::Air, false) => "jump",
            (Footing::Air, true) => "crouch_idle",
            (Footing::Ground, true) if stands => "crouch_idle",
            (Footing::Ground, true) => "crouch_walk",
            (Footing::Ground, false) if stands => "idle",
            (Footing::Ground, false) if !self.runs => "walk",
            (Footing::Ground, false) => "run",
        };
        let found = CLIPS.iter().find(|clip| clip.name == name);
        *found.expect("they are all there")
    }

    /// The same as [`Animations::use_set`].
    pub fn use_set(&mut self, set: &Arc<AnimationSet>) {
        self.animations.use_set(set);
    }

    pub fn animations(&self) -> &Animations {
        &self.animations
    }

    /// What others have to know at the last known place.
    pub fn stride(&self) -> Stride {
        let clip = self.animations.playback.clip();
        let clip = CLIPS.iter().position(|other| *other == clip);
        let time = self.animations.times.1;
        // Numbers that are too large become the most that fits.
        Stride {
            clip: clip.unwrap_or_default() as u8,
            begun: (ticks(time - self.animations.begun) as u8).min(Stride::MAX_BEGUN),
            landed: ticks(time - self.animations.landed) as u8,
            round: (self.animations.rounds.rem_euclid(1.0) * ROUND).round() as u32 as u16,
        }
    }
}

/// The parts of a round in a stride.
const ROUND: f64 = 65_536.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> Arc<AnimationSet> {
        Arc::default()
    }

    fn moved(footing: Footing, ducked: bool, by: Vec3) -> Playing {
        let start = Gait::new(&set(), Footing::Ground, ducked, 5.0);
        let next = start.next(footing, ducked, by, 0.0, 5.5);
        *next.animations.playing(5.5).last().unwrap()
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
            (Water, false, Vec3::new(2.4, 0.0, 3.2), "climb", 0.6),
        ] {
            let shown = moved(footing, ducked, by);
            assert_eq!(shown.clip.name, name);
            assert!((shown.seconds - seconds).abs() < 1e-6, "{shown:?}");
        }
    }

    /// The names after moving `by` in each thirtieth of a second.
    fn names(by: impl IntoIterator<Item = (Footing, Vec3)>) -> Vec<&'static str> {
        let mut last = Gait::new(&set(), Footing::Ground, false, 0.0);
        let times = (0..).map(|i| f64::from(i) / 30.0);
        let steps = by.into_iter().zip(times);
        let names = steps.map(|((footing, by), from)| {
            last = last.next(footing, false, by, 0.0, from + 1.0 / 30.0);
            last.animations.playback.clip().name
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
        let climbs = Gait::new(&set(), Footing::Ladder, false, 5.0);
        let by = Vec3::X * 0.1;
        let walks = climbs.next(Footing::Ground, false, by, 0.0, 5.1);
        let (known, later) = (
            walks.animations.playing(5.1),
            walks.animations.playing(5.15),
        );
        assert_eq!((known.len(), later.len()), (2, 2));
        for (known, later) in known.iter().zip(&later) {
            assert_eq!(known.seconds, later.seconds);
        }
        assert!(known[1].share < later[1].share);
        // The fade ends, and nobody walks on the spot.
        let [walk] = walks.animations.playing(9.0)[..] else {
            panic!("only one is left");
        };
        assert_eq!((walk.clip.name, walk.seconds), ("walk", known[1].seconds));

        let stands = Gait::new(&set(), Footing::Ground, false, 5.0);
        assert_eq!(stands.animations.playing(9.0)[0].seconds, 9.0);
    }

    /// Who walks and then runs has moved as far as the feet have, in every
    /// interval, and both animations are at the same part of a round.
    #[test]
    fn walking_and_running_keep_their_steps_together() {
        let mut last = Gait::new(&set(), Footing::Ground, false, 0.0);
        let mut both = 0;
        for i in 0..60 {
            let (from, to) = (f64::from(i) / 30.0, f64::from(i + 1) / 30.0);
            let speed = if i < 30 { 2.0 } else { 8.0 };
            let by = Vec3::X * speed / 30.0;
            last = last.next(Footing::Ground, false, by, 0.0, to);
            let rounds = |time| -> Vec<f64> {
                let playing = last.animations.playing(time).into_iter();
                let steps =
                    playing.filter_map(|p| Some(p.seconds / round_seconds(&set(), p.clip.name)?));
                steps.collect()
            };
            let (before, after) = (rounds(from), rounds(to));
            assert!(after.iter().all(|r| (r - after[0]).abs() < 1e-9));
            let metres =
                round_metres(&set(), last.animations.playback.at((from + to) / 2.0)).unwrap();
            let way = (after.last().unwrap() - before.last().unwrap()) * metres;
            assert!((way - f64::from(by.x)).abs() < 1e-6, "{way} in {i}");
            both += usize::from(after.len() > 1 && i > 10);
        }
        assert!(both > 3, "{both}");
    }

    /// Someone who runs, ducks, jumps, climbs and stands, for a server that
    /// tells it to two others. One hears everything, and one misses a lot and
    /// came later.
    #[test]
    fn who_only_gets_strides_agrees_on_the_animations() {
        use Footing::*;
        let doings = [
            (Ground, false, Vec3::X * 8.0),
            (Ground, false, Vec3::ZERO),
            (Ground, true, Vec3::X * 2.0),
            (Air, false, Vec3::new(3.0, 0.0, 1.0)),
            (Ground, false, Vec3::X * -1.5),
            (Ladder, false, Vec3::Z * 1.5),
        ];
        let doings = doings.iter().cycle().take(18);
        let doings: Vec<_> = doings
            .enumerate()
            .flat_map(|(i, doing)| vec![*doing; 9 + i % 4])
            .collect();
        let time = |snapshot: usize| snapshot as f64 / 30.0;
        let mut gait = Gait::new(&set(), Ground, false, time(0));
        let mut hears = Animations::new(&set(), gait.stride(), time(0));
        let mut misses = None;
        let mut compared = 0;
        for (i, (footing, ducked, speed)) in doings.into_iter().enumerate() {
            let to = time(i + 1);
            gait = gait.next(footing, ducked, speed / 30.0, 0.0, to);
            let bytes = gait.stride().to_bytes();
            let stride = Stride::from_bytes(bytes).unwrap();
            assert_eq!(stride, gait.stride());
            hears = hears.next(stride, to);
            let same = |a: &Animations, at: f64| {
                let (a, b) = (a.playing(at), gait.animations.playing(at));
                assert_eq!(a.len(), b.len(), "{i}: {a:?} {b:?}");
                for (a, b) in a.iter().zip(&b) {
                    assert_eq!(a.clip, b.clip, "{i}");
                    assert!((a.share - b.share).abs() < 1e-6, "{i}: {a:?} {b:?}");
                    // Whole rounds of an animation look the same.
                    let length = round_seconds(&set(), a.clip.name);
                    let length = length.or((a.clip.name == "climb").then_some(0.6));
                    let off = a.seconds - b.seconds;
                    let off = off - length.map_or(0.0, |length| (off / length).round() * length);
                    assert!(off.abs() < 1e-4, "{i}: {a:?} {b:?}");
                }
            };
            same(&hears, to - 0.01);
            same(&hears, to);
            // Three in a row are lost, and then six arrive.
            if i < 40 || i % 9 < 3 {
                continue;
            }
            let known = misses.take();
            let next = known.map_or_else(
                || Animations::new(&set(), stride, to),
                |m: Animations| m.next(stride, to),
            );
            // What fades out may have been missed, but not what covers it.
            let (last, ours) = (next.playing(to), gait.animations.playing(to));
            let (last, ours) = (last.last().unwrap(), ours.last().unwrap());
            assert_eq!(last.clip, ours.clip, "{i}");
            if i % 9 == 8 {
                same(&next, to);
                compared += 1;
            }
            misses = Some(next);
        }
        assert!(compared > 10, "{compared}");
    }

    #[test]
    fn a_stride_without_an_animation_is_refused() {
        assert_eq!(Stride::from_bytes([7, 0, 0, 0]), None);
        assert_eq!(Stride::from_bytes([0; 4]), Some(Stride::default()));
    }

    /// Someone who walks, runs, stops, jumps and goes back, for clients with many and
    /// with few pictures or snapshots a second.
    #[test]
    fn feet_touch_the_ground_once_at_any_rate() {
        let mut set = AnimationSet::default();
        let file = "[moves.walk]\nevents = [{ at = 0.0, sound = \"left\" }, { at = 0.45, sound = \"right\" }]
            [moves.run]\nevents = [{ at = 0.0, sound = \"left\" }, { at = 0.3, sound = \"right\" }]";
        set.change(file.as_bytes()).unwrap();
        let set = Arc::new(set);
        let doings = [2.0, 8.0, 0.0, 8.0, 3.0, -2.0];
        let steps = |rate: usize| {
            let mut gait = Gait::new(&set, Footing::Ground, false, 0.0);
            let mut all: Vec<(f64, String)> = Vec::new();
            for i in 0..doings.len() * 2 * rate {
                let speed = doings[i / (2 * rate)];
                let by = Vec3::X * speed / rate as f32;
                let to = (i + 1) as f64 / rate as f64;
                gait = gait.next(Footing::Ground, false, by, 0.0, to);
                let events = gait.animations.events().into_iter();
                all.extend(events.map(|(time, sound)| (time, sound.into())));
            }
            all
        };
        for rate in [60, 30, 20] {
            let all = steps(rate);
            // Forwards, the feet take turns.
            let forwards: Vec<_> = all.iter().filter(|(time, _)| *time < 9.9).collect();
            for two in forwards.windows(2) {
                if two[0].0 < 6.0 && two[1].0 > 4.0 {
                    continue; // Stood still meanwhile, and lifted a foot.
                }
                assert_ne!(two[0].1, two[1].1, "{rate}: {all:?}");
                assert!(two[0].0 < two[1].0);
            }
            // About 52 metres, with 2.4 of them between two steps of a runner and 0.6
            // of someone who walks.
            assert!(
                (27..=31).contains(&forwards.len()),
                "{rate}: {}",
                forwards.len()
            );
            assert!((5..=8).contains(&(all.len() - forwards.len())), "{all:?}");
        }
    }
}
