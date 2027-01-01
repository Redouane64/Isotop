// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{MAX_COORDINATE, Pose};
use glam::{Quat, Vec3};
use paths::{Path, Paths};
use std::f32::consts::TAU;

/// On each axis. Enough to get from one end of the largest map to the other.
pub(crate) const MAX_PLACE: f32 = 2.0 * MAX_COORDINATE;
/// Slower than this would take longer than any game.
const MIN_PER_TICK: f32 = 1e-4;
/// In metres. Faster ones could jump over a player without touching them.
pub const MAX_PER_TICK: f32 = 0.6;
/// The same for turning, in radians.
const MIN_TURN_PER_TICK: f32 = 1e-5;
const MAX_TURN_PER_TICK: f32 = 0.2;
/// The smallest gain in speed, in metres per tick and tick.
const MIN_GAIN: f32 = 1e-6;
/// Further along a path would lose digits.
const MAX_DISTANCE: f64 = 1e9;

/// Where a door, a train or anything else that moves is at every tick. The client and
/// the server calculate each place from this, so that it only has to be sent when it
/// changes, and the client can tell where it will be.
///
/// All places are always in reach of the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion(Way);

/// How something moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Still(Pose),
    Line(Line),
    Turn(Turn),
    Follow(Follow),
    Tumble(Tumble),
    /// It broke here during this tick, and is gone since. It never forgets its past, so
    /// whoever hears of it late still learns when and where.
    Broken {
        pose: Pose,
        tick: u32,
    },
}

/// On a straight line at an even speed, turned in the same way all the time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub from: Pose,
    /// The `place` of its pose at the end.
    pub to: Vec3,
    pub start: u32,
    /// Not 0.
    pub ticks: u32,
}

/// Turning around the pivot of `base`, at an even speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    /// Where it is at the angle 0.
    pub base: Pose,
    /// 1 long. Seen against its direction, angles go to the left.
    pub axis: Vec3,
    /// In radians, and can be more than a whole turn.
    pub from: f32,
    /// Infinite for something that never stops.
    pub to: f32,
    pub start: u32,
    /// Radians per tick, more than 0.
    pub speed: f32,
}

/// On a straight line while it also turns to another pose by the short way around, both at
/// an even speed. This is how things go on that fall and turn freely.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tumble {
    pub from: Pose,
    /// The `place` of its pose at the end. The pivot stays the same.
    pub to: Vec3,
    /// 1 long.
    pub turn: Quat,
    pub start: u32,
    /// Not 0.
    pub ticks: u32,
}

/// Along a path of the map. It gains speed evenly, goes on, and slows down in time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follow {
    /// Its number in `Paths`.
    pub path: u16,
    /// The distance on `home_path` that belongs to where the map puts it.
    pub home: f64,
    /// The path that it was on first, by its number. On every other one it is placed and
    /// turned as it was there, so it can change from one to the other.
    pub home_path: u16,
    /// Distances on the path, in metres.
    pub from: f64,
    /// Infinite for something that never stops, on a closed path.
    pub to: f64,
    pub start: u32,
    /// How fast it is at the start, on its way to `to`. All speeds are in metres per tick.
    pub enter: f32,
    /// The fastest it gets.
    pub speed: f32,
    /// How much faster or slower it gets in a tick.
    pub gain: f32,
    /// How far apart the two places are that touch the path. A long wagon lies in a bend
    /// like this.
    pub axles: f32,
    pub faces: Faces,
}

/// Where something is that follows another one on its path, as a wagon follows a train.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behind {
    /// How far behind, in metres along the path.
    pub distance: f64,
    /// As in [`Follow`], like the rest.
    pub home: f64,
    pub home_path: u16,
    pub axles: f32,
    pub faces: Faces,
}

/// How something turns with its path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Faces {
    /// Not at all.
    #[default]
    Nowhere,
    /// Only to the sides, and stays level.
    Sides,
    /// Also uphill and downhill.
    Everywhere,
}

impl Faces {
    /// In the order of their numbers.
    pub const ALL: [Self; 3] = [Self::Nowhere, Self::Sides, Self::Everywhere];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|faces| faces.name() == name)
    }

    /// What maps and scripts call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nowhere => "nowhere",
            Self::Sides => "sides",
            Self::Everywhere => "everywhere",
        }
    }
}

impl Behind {
    /// Whether numbers from outside are in their limits.
    pub fn is_possible(self) -> bool {
        let is_near = |distance: f64| distance.abs() <= MAX_DISTANCE;
        is_near(self.distance) && is_near(self.home) && (0.0..=MAX_COORDINATE).contains(&self.axles)
    }
}

impl Default for Motion {
    fn default() -> Self {
        Self::still(Pose::HOME)
    }
}

impl From<Follow> for Motion {
    /// With all numbers brought into their limits.
    fn from(follow: Follow) -> Self {
        let speed = limited(follow.speed, MIN_PER_TICK, MAX_PER_TICK);
        let finite = |distance: f64| match distance.is_nan() {
            true => 0.0,
            false => distance.clamp(-MAX_DISTANCE, MAX_DISTANCE),
        };
        Self(Way::Follow(Follow {
            home: finite(follow.home),
            from: finite(follow.from),
            to: match follow.to.is_infinite() {
                true => follow.to,
                false => finite(follow.to),
            },
            enter: limited(follow.enter, 0.0, speed),
            speed,
            gain: limited(follow.gain, MIN_GAIN, MAX_PER_TICK),
            axles: limited(follow.axles, 0.0, MAX_COORDINATE),
            ..follow
        }))
    }
}

impl Motion {
    pub fn still(at: impl Into<Pose>) -> Self {
        Self(Way::Still(at.into()))
    }

    /// Where nobody can see or touch it, for shapes that are hidden or whose entity was removed.
    pub fn gone() -> Self {
        Self::still(Pose::GONE)
    }

    /// Like `gone`, for something that broke here during this tick.
    pub fn broken(pose: Pose, tick: u32) -> Self {
        Self(Way::Broken { pose, tick })
    }

    /// Where and at which tick it broke, for a motion from `broken`.
    pub fn broke(self) -> Option<(Pose, u32)> {
        match self.0 {
            Way::Broken { pose, tick } => Some((pose, tick)),
            _ => None,
        }
    }

    /// `None` if numbers from outside are not what a motion can have.
    pub fn checked(way: Way) -> Option<Self> {
        let is_right = match way {
            Way::Still(_) | Way::Broken { .. } => true,
            Way::Line(line) => line.ticks > 0 && line.to == in_reach(line.to),
            Way::Turn(turn) => {
                turn.axis.is_normalized()
                    && turn.from.is_finite()
                    && !turn.to.is_nan()
                    && (MIN_TURN_PER_TICK..=MAX_TURN_PER_TICK).contains(&turn.speed)
            }
            Way::Follow(follow) => Self::from(follow).0 == way,
            Way::Tumble(tumble) => {
                let Tumble { from, to, turn, .. } = tumble;
                tumble.ticks > 0 && Pose::new(to, turn, from.pivot()).is_some()
            }
        };
        is_right.then_some(Self(way))
    }

    pub fn way(self) -> Way {
        self.0
    }

    /// A line without a turn. `None` if it takes no time or leads too far away.
    pub fn new(from: Vec3, to: Vec3, start: u32, ticks: u32) -> Option<Self> {
        let is_near = from == in_reach(from);
        let from = from.into();
        Self::checked(Way::Line(Line {
            from,
            to,
            start,
            ticks,
        }))
        .filter(|_| is_near)
    }

    /// On a straight line, this many metres a tick, until the `place` of its pose is `to`.
    ///
    /// For something that stands still, `start` can be in the future. Players
    /// who hear of it in time see it start smoothly.
    pub fn line(from: Pose, to: Vec3, start: u32, per_tick: f32) -> Self {
        let to = in_reach(to);
        let per_tick = limited(per_tick, MIN_PER_TICK, MAX_PER_TICK);
        // Rounding must not add a tick.
        let ticks = (from.place().distance(to) / per_tick - 0.01).ceil();
        Self(Way::Line(Line {
            from,
            to,
            start,
            ticks: ticks.max(1.0) as u32,
        }))
    }

    /// Turns around the pivot of `base`, from one angle to another, this many radians a
    /// tick. `None` for an axis without a direction, or angles that are no numbers.
    ///
    /// What is far from the pivot is faster. `World::turn_to` slows it down enough.
    pub fn turning(turn: Turn) -> Option<Self> {
        let speed = limited(turn.speed, MIN_TURN_PER_TICK, MAX_TURN_PER_TICK);
        let axis = turn.axis.try_normalize()?;
        Self::checked(Way::Turn(Turn {
            axis,
            speed,
            ..turn
        }))
    }

    /// Straight to another pose, in this many ticks. `None` if that is no time.
    pub fn tumbling(from: Pose, to: Pose, start: u32, ticks: u32) -> Option<Self> {
        let to = to.around(from.pivot());
        Self::checked(Way::Tumble(Tumble {
            from,
            to: to.place(),
            turn: to.turn(),
            start,
            ticks,
        }))
    }

    pub fn at(self, tick: u32, paths: &Paths) -> Pose {
        let passed = |start: u32| tick.saturating_sub(start);
        match self.0 {
            Way::Still(pose) => pose,
            Way::Line(line) => {
                let passed = passed(line.start);
                let from = line.from.place();
                let place = match passed >= line.ticks {
                    true => line.to,
                    false => from.lerp(line.to, passed as f32 / line.ticks as f32),
                };
                line.from.moved_to(place)
            }
            Way::Turn(turn) => turn.at(turn.angle(passed(turn.start))),
            Way::Follow(follow) => follow.at(follow.distance(passed(follow.start)), paths),
            Way::Tumble(tumble) => {
                let passed = passed(tumble.start).min(tumble.ticks);
                tumble.at(passed as f32 / tumble.ticks as f32)
            }
            Way::Broken { pose, tick: broke } => match tick < broke {
                true => pose,
                false => Pose::GONE,
            },
        }
    }

    /// Whether it is on its way at some time.
    pub fn is_still(self) -> bool {
        matches!(self.0, Way::Still(_))
    }

    /// The first tick, and the one at which it arrives. That is `u32::MAX` for something
    /// that never does. `None` for something that stands still.
    pub fn time(self) -> Option<(u32, u32)> {
        let (start, ticks) = match self.0 {
            Way::Still(_) => return None,
            Way::Line(line) => (line.start, line.ticks),
            Way::Turn(turn) => (turn.start, turn.ticks()),
            Way::Follow(follow) => (follow.start, follow.ticks()),
            Way::Tumble(tumble) => (tumble.start, tumble.ticks),
            Way::Broken { tick, .. } => (tick.saturating_sub(1), 1),
        };
        Some((start, start.saturating_add(ticks)))
    }

    /// Whether it has left the place where it starts.
    pub fn has_started(self, tick: u32) -> bool {
        self.time().is_none_or(|(start, _)| tick > start)
    }

    pub fn has_arrived(self, tick: u32) -> bool {
        self.time().is_none_or(|(_, end)| tick >= end)
    }

    /// Whether it is somewhere else at some tick than when it starts.
    pub fn leads_away(self) -> bool {
        match self.0 {
            Way::Still(_) => false,
            Way::Line(line) => line.from.place() != line.to,
            Way::Turn(turn) => turn.from != turn.to,
            Way::Follow(follow) => follow.from != follow.to,
            Way::Tumble(tumble) => tumble.from != tumble.end(),
            Way::Broken { .. } => true,
        }
    }

    /// Where it is in the end, or at its last possible tick if it never stops.
    pub fn end(self, paths: &Paths) -> Pose {
        self.at(self.time().map_or(0, |(_, end)| end), paths)
    }

    /// Where it is after a share of its way, from 0 to 1, however long that takes. One that
    /// never stops stays where it starts.
    pub fn at_share(self, share: f64, paths: &Paths) -> Pose {
        let between = |from: f64, to: f64| match to.is_finite() {
            true => from + (to - from) * share,
            false => from,
        };
        match self.0 {
            Way::Still(pose) | Way::Broken { pose, .. } => pose,
            Way::Line(line) => {
                let place = line.from.place().lerp(line.to, share as f32);
                line.from.moved_to(place)
            }
            Way::Turn(turn) => turn.at(between(turn.from.into(), turn.to.into()) as f32),
            Way::Follow(follow) => follow.at(between(follow.from, follow.to), paths),
            Way::Tumble(tumble) => tumble.at(share as f32),
        }
    }

    /// The pose on its way that is nearest to one, to find out where it was stopped.
    pub fn nearest(self, to: Pose, paths: &Paths) -> Pose {
        match self.0 {
            Way::Still(pose) | Way::Broken { pose, .. } => pose,
            Way::Line(line) => {
                let from = line.from.place();
                let way = line.to - from;
                let to = to.around(line.from.pivot()).place();
                let share = (to - from).dot(way) / way.length_squared().max(f32::MIN_POSITIVE);
                line.from.moved_to(from + way * share.clamp(0.0, 1.0))
            }
            Way::Turn(turn) => {
                let turned = to.turn() * turn.base.turn().inverse();
                let angle = 2.0 * turned.xyz().dot(turn.axis).atan2(turned.w);
                let (from, to) = (turn.from.into(), turn.to.into());
                turn.at(within(angle.into(), from, to, TAU.into()) as f32)
            }
            Way::Follow(follow) => {
                let Some(path) = paths.get(follow.path) else {
                    return Pose::HOME;
                };
                let Some(home_path) = paths.get(follow.home_path) else {
                    return Pose::HOME;
                };
                let (home, _) = follow.touch(follow.home, home_path);
                let distance = path.nearest(to.apply(home));
                let round = match path.is_closed() {
                    true => path.length(),
                    false => f64::INFINITY,
                };
                let distance = within(distance, follow.from, follow.to, round);
                follow.at(distance, paths)
            }
            Way::Tumble(tumble) => {
                let from = tumble.from.place();
                let way = tumble.to - from;
                let share = if way.length_squared() > 1e-6 {
                    let to = to.around(tumble.from.pivot()).place();
                    (to - from).dot(way) / way.length_squared()
                } else {
                    // It only turns.
                    let turned = |turn: Quat| tumble.from.turn().angle_between(turn);
                    turned(to.turn()) / turned(tumble.turn).max(f32::MIN_POSITIVE)
                };
                tumble.at(share.clamp(0.0, 1.0))
            }
        }
    }

    /// The same way at the same time, but this far from it. Only for lines and what stands
    /// still, `None` for others.
    pub fn beside(self, off: Vec3) -> Option<Self> {
        let way = match self.0 {
            Way::Still(pose) => Way::Still(pose.moved(off)),
            Way::Line(line) => Way::Line(Line {
                from: line.from.moved(off),
                to: in_reach(line.to + off),
                ..line
            }),
            _ => return None,
        };
        Some(Self(way))
    }

    /// The same from `tick` on, without a past that no longer matters. What is on a path
    /// stays there, for those that follow it.
    pub fn since(self, tick: u32, paths: &Paths) -> Self {
        let has_end = matches!(self.0, Way::Line(_) | Way::Turn(_) | Way::Tumble(_));
        let is_past = has_end && self.has_arrived(tick);
        match is_past {
            true => Self::still(self.end(paths)),
            false => self,
        }
    }
}

impl Turn {
    /// The angle this many ticks after the start.
    pub fn angle(self, passed: u32) -> f32 {
        if passed >= self.ticks() {
            return self.to;
        }
        let gone = f64::from(self.speed) * f64::from(passed);
        let angle = f64::from(self.from) + gone.copysign(f64::from(self.to - self.from));
        if self.to.is_infinite() {
            (angle % f64::from(TAU)) as f32
        } else {
            angle as f32
        }
    }

    fn ticks(self) -> u32 {
        // Rounding must not add a tick.
        let ticks = f64::from((self.to - self.from).abs()) / f64::from(self.speed) - 0.01;
        ticks.ceil() as u32
    }

    fn at(self, angle: f32) -> Pose {
        let angle = if angle.is_finite() { angle } else { 0.0 };
        if angle == 0.0 {
            return self.base;
        }
        let turn = Quat::from_axis_angle(self.axis, angle) * self.base.turn();
        self.base.turned_to(turn.normalize())
    }
}

impl Tumble {
    fn end(self) -> Pose {
        self.from.moved_to(self.to).turned_to(self.turn)
    }

    /// After a share of its way, from 0 to 1.
    fn at(self, share: f32) -> Pose {
        match share >= 1.0 {
            true => self.end(),
            false if share <= 0.0 => self.from,
            false => self.from.lerp(self.end(), share),
        }
    }
}

/// How it gains speed and slows down again.
struct Ride {
    /// The whole way.
    way: f64,
    enter: f64,
    fastest: f64,
    gain: f64,
    /// The ticks of its three parts.
    faster: f64,
    even: f64,
    slower: f64,
}

impl Follow {
    fn ride(self) -> Ride {
        let way = (self.to - self.from).abs();
        let (enter, speed) = (f64::from(self.enter), f64::from(self.speed));
        let braking = enter * enter / 2.0;
        // It brakes harder if there is no other way to stop in time.
        let gain = f64::from(self.gain).max(braking / way.max(f64::MIN_POSITIVE));
        let gain = if gain.is_finite() {
            gain
        } else {
            f64::MAX.sqrt()
        };
        let fastest = speed.min((gain * way + braking).sqrt()).max(enter);
        let faster = (fastest - enter) / gain;
        let slower = fastest / gain;
        let rest = way - (fastest + enter) / 2.0 * faster - fastest / 2.0 * slower;
        Ride {
            way,
            enter,
            fastest,
            gain,
            faster,
            even: if fastest > 0.0 {
                (rest / fastest).max(0.0)
            } else {
                0.0
            },
            slower,
        }
    }

    fn ticks(self) -> u32 {
        let Ride {
            faster,
            even,
            slower,
            way,
            ..
        } = self.ride();
        if way == 0.0 {
            return 0;
        }
        (faster + even + slower - 0.01).ceil() as u32
    }

    /// The distance on the path this many ticks after the start. A closed path goes on
    /// and on, so this can be more than its length.
    pub fn distance(self, passed: u32) -> f64 {
        if passed >= self.ticks() {
            return self.to;
        }
        let ride = self.ride();
        let passed = f64::from(passed);
        let first = |t: f64| (ride.enter + ride.gain / 2.0 * t) * t;
        let gone = if passed < ride.faster {
            first(passed)
        } else if passed < ride.faster + ride.even {
            first(ride.faster) + ride.fastest * (passed - ride.faster)
        } else {
            let left = ride.faster + ride.even + ride.slower - passed;
            ride.way - ride.gain / 2.0 * left * left
        };
        self.from + gone.clamp(0.0, ride.way).copysign(self.to - self.from)
    }

    /// How fast it is this many ticks after the start, in metres per tick.
    pub fn speed_at(self, passed: u32) -> f32 {
        if passed >= self.ticks() {
            return 0.0;
        }
        let ride = self.ride();
        let passed = f64::from(passed);
        let left = ride.faster + ride.even + ride.slower - passed;
        let speed = (ride.enter + ride.gain * passed).min(ride.gain * left);
        speed.clamp(0.0, ride.fastest) as f32
    }

    /// What something on its way does that is now told to go to another place, as `fresh`
    /// says, in the same direction. If it does not have to brake yet, it is the same as
    /// until now, so nobody notices. `fresh` begins where it is now.
    pub fn redirected(self, fresh: Self, now: u32) -> Self {
        let passed = now.saturating_sub(self.start);
        let same = Self {
            to: fresh.to,
            ..self
        };
        let is_as_wanted = Self {
            from: self.from,
            start: self.start,
            enter: self.enter,
            ..fresh
        } == same;
        let (speed, far) = (self.speed_at(passed), self.distance(passed));
        let is_same = (same.distance(passed) - far).abs() < 1e-3
            && (same.speed_at(passed) - speed).abs() < 1e-5;
        match is_as_wanted && is_same {
            true => same,
            false => Self {
                start: now,
                enter: speed,
                ..fresh
            },
        }
    }

    /// Going on as before from `tick` on, but along another path, which is the same where it
    /// is then. There it is `at` this distance.
    pub fn switched(self, path: u16, at: f64, tick: u32) -> Self {
        let passed = tick.saturating_sub(self.start);
        Self {
            path,
            from: at,
            to: at + (self.to - self.distance(passed)),
            start: self.start.max(tick),
            enter: self.speed_at(passed),
            ..self
        }
    }

    /// That of something behind it. Both start, brake and arrive at the same ticks, so the
    /// distance between them stays the same.
    pub fn followed(self, behind: Behind) -> Self {
        Self {
            home: behind.home,
            home_path: behind.home_path,
            from: self.from - behind.distance,
            to: self.to - behind.distance,
            axles: behind.axles,
            faces: behind.faces,
            ..self
        }
    }

    /// Whether it is on its way to the start of the path.
    pub fn goes_back(self) -> bool {
        self.to < self.from
    }

    /// Standing where it is at a tick.
    pub fn stopped(self, tick: u32) -> Self {
        let here = self.distance(tick.saturating_sub(self.start));
        Self {
            from: here,
            to: here,
            start: tick,
            enter: 0.0,
            ..self
        }
    }

    /// Braking gently from `tick` on. `room` is where it can go, as `Path::room` says.
    pub fn braking(self, tick: u32, room: Option<(f64, f64)>) -> Self {
        let here = self.stopped(tick);
        let enter = self.speed_at(tick.saturating_sub(self.start));
        let way = f64::from(enter).powi(2) / 2.0 / f64::from(self.gain);
        let to = here.from + if self.goes_back() { -way } else { way };
        Self {
            to: room.map_or(to, |(first, last)| to.clamp(first, last)),
            enter,
            ..here
        }
    }

    /// Where it is at a distance on the path.
    pub fn at(self, distance: f64, paths: &Paths) -> Pose {
        let (Some(path), Some(home_path)) = (paths.get(self.path), paths.get(self.home_path))
        else {
            return Pose::HOME;
        };
        let is_home = self.path == self.home_path && distance == self.home;
        if is_home || !distance.is_finite() {
            return Pose::HOME;
        }
        let ((home, before), (place, turn)) =
            (self.touch(self.home, home_path), self.touch(distance, path));
        let turn = match self.faces {
            Faces::Nowhere => Quat::IDENTITY,
            _ => (turn * before.inverse()).normalize(),
        };
        Pose::new(in_reach(place - home), turn, in_reach(home)).unwrap_or(Pose::HOME)
    }

    /// The middle between the two places that touch the path, and how it is turned there.
    pub fn touch(self, distance: f64, path: &Path) -> (Vec3, Quat) {
        let half = f64::from(self.axles) / 2.0;
        let distance = match path.room(self.axles.into()) {
            Some((first, last)) => distance.clamp(first, last),
            None => distance,
        };
        let spot = path.at(distance);
        let (behind, ahead) = (
            path.at(distance - half).place,
            path.at(distance + half).place,
        );
        let (place, ahead) = match (ahead - behind).try_normalize() {
            Some(direction) if self.axles > 0.0 => ((behind + ahead) / 2.0, direction),
            _ => (spot.place, spot.direction),
        };
        let yaw = Quat::from_rotation_z(ahead.y.atan2(ahead.x));
        let turn = match self.faces {
            Faces::Everywhere => yaw * Quat::from_rotation_y(-ahead.z.clamp(-1.0, 1.0).asin()),
            _ => yaw,
        };
        (place, turn)
    }
}

/// The number between two others that is nearest to `number`, which stands for the same
/// after each `round`. Only `to` can be infinite.
fn within(number: f64, from: f64, to: f64, round: f64) -> f64 {
    let (low, high) = (from.min(to), from.max(to));
    if round.is_infinite() {
        return number.clamp(low, high);
    }
    // One round is enough, if there is no first one.
    let start = if low.is_finite() { low } else { high - round };
    let first = start + (number - start).rem_euclid(round);
    if first <= high {
        first
    } else if first - high < start + round - first {
        high
    } else {
        low
    }
}

/// Also turns "not a number" into the smallest.
fn limited(number: f32, min: f32, max: f32) -> f32 {
    if number > min { number.min(max) } else { min }
}

/// Also turns "not a number" into a place.
pub(crate) fn in_reach(place: Vec3) -> Vec3 {
    Vec3::from_array(place.to_array().map(|n| {
        if n.is_nan() {
            0.0
        } else {
            n.clamp(-MAX_PLACE, MAX_PLACE)
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use paths::Point;
    use std::f32::consts::{FRAC_PI_2, PI};

    fn none() -> Paths {
        Paths::default()
    }

    /// Two straights of 20 m and two half circles with a radius of 5 m.
    fn oval() -> Paths {
        let corners = [(0.0, 0.0), (30.0, 0.0), (30.0, 10.0), (0.0, 10.0)];
        let points = corners.map(|(x, y)| Point {
            place: Vec3::new(x, y, 0.0),
            radius: Some(5.0),
        });
        [Path::new(&points, true).unwrap()].into_iter().collect()
    }

    fn around() -> Follow {
        Follow {
            path: 0,
            home: 0.0,
            home_path: 0,
            from: 0.0,
            to: 51.0,
            start: 100,
            enter: 0.0,
            speed: 0.1,
            gain: 0.001,
            axles: 0.0,
            faces: Faces::Sides,
        }
    }

    #[test]
    fn a_line_is_even_and_ends_exactly() {
        let up = Vec3::Z * 3.0;
        let motion = Motion::line(Pose::HOME, up, 100, 0.05);
        let at = |tick| motion.at(tick, &none()).place();
        assert_eq!(at(100), Vec3::ZERO);
        assert_eq!(at(99), Vec3::ZERO);
        assert!(!motion.has_started(100) && motion.has_started(101));
        assert!((at(130).z - 1.5).abs() < 1e-5);
        assert!(!motion.has_arrived(159) && motion.has_arrived(160));
        assert_eq!(at(160), up);
        assert_eq!(at(u32::MAX), up);
        assert_eq!(motion.since(159, &none()), motion);
        assert_eq!(motion.since(160, &none()), Motion::still(up));

        // Turning around starts where it is.
        let back = Motion::line(motion.at(130, &none()), Vec3::ZERO, 130, 0.05);
        assert_eq!(back.at(130, &none()), motion.at(130, &none()));
        assert_eq!(back.at(160, &none()), Pose::HOME);
    }

    #[test]
    fn what_broke_remembers_when_and_where() {
        let place = Pose::from(Vec3::new(1.0, 2.0, 3.0));
        let broken = Motion::broken(place, 50);
        assert_eq!(broken.at(49, &none()), place);
        assert_eq!(broken.at(50, &none()), Pose::GONE);
        assert_eq!(broken.since(9000, &none()).broke(), Some((place, 50)));
        assert_eq!(Motion::gone().broke(), None);
    }

    #[test]
    fn a_turn_is_even_and_comes_back_exactly() {
        let base = Pose::HOME.around(Vec3::new(4.0, 0.0, 0.0));
        let door = |from, to| Turn {
            base,
            axis: Vec3::Z,
            from,
            to,
            start: 10,
            speed: 0.05,
        };
        let opens = Motion::turning(door(0.0, FRAC_PI_2)).unwrap();
        let yaw = |motion: Motion, tick| motion.at(tick, &none()).yaw();
        assert_eq!(opens.at(10, &none()), base);
        assert!((yaw(opens, 20) - 0.5).abs() < 1e-5);
        assert!((yaw(opens, 500) - FRAC_PI_2).abs() < 1e-5);
        assert!(!opens.has_arrived(41) && opens.has_arrived(42));
        let corner = opens.end(&none()).apply(Vec3::ZERO);
        assert!(corner.distance(Vec3::new(4.0, -4.0, 0.0)) < 1e-5);
        let closes = Motion::turning(door(FRAC_PI_2, 0.0)).unwrap();
        assert!((yaw(closes, 20) - (FRAC_PI_2 - 0.5)).abs() < 1e-5);
        assert_eq!(closes.end(&none()), base);
        // More than a whole turn, and without an end.
        let twice = Motion::turning(door(0.0, 2.0 * TAU)).unwrap();
        assert!(!twice.has_arrived(250));
        let fan = Motion::turning(door(0.0, f32::NEG_INFINITY)).unwrap();
        assert!(!fan.has_arrived(u32::MAX - 1));
        assert!((yaw(fan, 20) + 0.5).abs() < 1e-5);
        let long = 10 + 60 * 3600 * 24;
        assert!((yaw(fan, long + 1) - yaw(fan, long) + 0.05).abs() < 1e-3);
    }

    #[test]
    fn a_train_speeds_up_slows_down_and_arrives_exactly() {
        let paths = oval();
        let follow = around();
        let motion = Motion::from(follow);
        let (start, end) = motion.time().unwrap();
        let mut last = (0.0, 0.0);
        for tick in start..=end {
            let distance = follow.distance(tick - start);
            let speed = distance - last.0;
            assert!((-1e-9..=0.1 + 1e-6).contains(&speed), "{speed} at {tick}");
            assert!((speed - last.1).abs() < 0.0011, "{speed} at {tick}");
            let told = f64::from(follow.speed_at(tick - start));
            assert!((told - speed).abs() < 0.0011, "{told} is not {speed}");
            last = (distance, speed);
        }
        assert_eq!(last.0, 51.0);
        // 10 m to speed up and slow down, and 46 m at the full speed.
        let ticks = end - start;
        assert!((609..=612).contains(&ticks), "{ticks}");
        // On the way back it looks the other way.
        let yaw = motion.at(100 + 500, &paths).yaw();
        assert!(yaw.abs() > PI - 1e-3, "{yaw}");
    }

    #[test]
    fn a_change_on_the_way_goes_on_at_the_same_speed() {
        let first = around();
        let passed = 70;
        let second = Follow {
            from: first.distance(passed),
            to: 20.0,
            enter: first.speed_at(passed),
            ..first
        };
        let step = first.distance(passed) - first.distance(passed - 1);
        assert!((second.distance(1) - second.from - step).abs() < 0.002);
        assert_eq!(second.distance(u32::MAX), 20.0);
        // Too near to stop gently, but it still stops there.
        let near = Follow {
            to: second.from + 0.01,
            ..second
        };
        assert!(near.ticks() < 5);
        assert_eq!(near.distance(5), near.to);
        // One that is there already.
        let there = Follow {
            to: second.from,
            ..second
        };
        assert_eq!((there.ticks(), there.distance(0)), (0, there.to));
    }

    #[test]
    fn what_follows_keeps_its_distance_and_can_be_left_alone() {
        let wagon = Behind {
            distance: 20.0 / 3.0,
            home: 7.0,
            home_path: 0,
            axles: 2.0,
            faces: Faces::Everywhere,
        };
        for to in [51.0, -300.0, f64::INFINITY] {
            let train = Follow { to, ..around() };
            let behind = train.followed(wagon);
            assert_eq!((behind.home, behind.axles), (7.0, 2.0));
            for passed in 0..4000 {
                let gap = train.distance(passed) - behind.distance(passed);
                assert!((gap - wagon.distance).abs() < 1e-6, "{gap} after {passed}");
            }
            let tick = 300;
            let alone = behind.braking(tick, None);
            let now = behind.distance(tick - 100);
            assert_eq!(alone.distance(0), now);
            let first = alone.distance(1) - now;
            assert!((first.abs() - 0.1).abs() < 0.002, "{first}");
            assert_eq!(first < 0.0, train.goes_back());
            // 0.1 m a tick, and 0.001 less in each.
            let way = alone.distance(u32::MAX) - now;
            assert!((way.abs() - 5.0).abs() < 0.01, "{way}");
            let near = behind.braking(tick, Some((now - 1.0, now + 1.0)));
            assert_eq!((near.to - now).abs(), 1.0);
            let stopped = behind.stopped(tick);
            assert_eq!((stopped.distance(0), stopped.distance(99)), (now, now));
        }
    }

    #[test]
    fn a_long_wagon_touches_the_path_twice() {
        let paths = oval();
        let path = paths.get(0).unwrap();
        let wagon = Follow {
            axles: 4.0,
            home: 10.0,
            from: 10.0,
            to: f64::INFINITY,
            ..around()
        };
        let motion = Motion::from(wagon);
        let home = path.at(10.0).place;
        let (mut before, mut tick) = (Pose::HOME, 100);
        while wagon.distance(tick - 100) < 200.0 {
            tick += 1;
            let pose = motion.at(tick, &paths);
            for axle in [-2.0, 2.0] {
                let axle = pose.apply(home + Vec3::X * axle);
                let far = path.at(path.nearest(axle)).place.distance(axle);
                assert!(far < 0.03, "{far} at {tick}");
            }
            assert!(pose.place().distance(before.place()) < 0.11);
            before = pose;
        }
        assert!(!motion.has_arrived(tick));
    }

    #[test]
    fn the_nearest_pose_is_where_it_was_stopped() {
        let paths = oval();
        let turn = |from, to| {
            let turn = Turn {
                base: Pose::HOME.around(Vec3::X * 4.0),
                axis: Vec3::Z,
                from,
                to,
                start: 100,
                speed: 0.02,
            };
            Motion::turning(turn).unwrap()
        };
        let follow = |from, to| Follow {
            home: 10.0,
            from,
            to,
            axles: 2.0,
            ..around()
        };
        let tumble = |to, angle| {
            let from = Pose::HOME.around(Vec3::Y);
            let turn = Quat::from_axis_angle(Vec3::new(0.6, 0.0, 0.8), angle);
            let to = Pose::new(to, turn, Vec3::Y).unwrap();
            Motion::tumbling(from, to, 100, 300).unwrap()
        };
        let motions = [
            Motion::line(Pose::HOME, Vec3::new(9.0, 3.0, 0.0), 100, 0.1),
            turn(0.0, FRAC_PI_2),
            turn(FRAC_PI_2, -3.0),
            turn(0.5, f32::INFINITY),
            turn(0.5, f32::NEG_INFINITY),
            tumble(Vec3::new(9.0, 3.0, 0.0), 2.5),
            tumble(Vec3::ZERO, 2.5),
            follow(10.0, 45.0).into(),
            follow(45.0, -30.0).into(),
            follow(30.0, f64::INFINITY).into(),
            follow(30.0, f64::NEG_INFINITY).into(),
        ];
        let is_near = |a: Pose, b: Pose| {
            let (a, b) = (a.around(Vec3::ZERO), b.around(Vec3::ZERO));
            a.place().distance(b.place()) < 0.1 && a.turn().dot(b.turn()).abs() > 0.999
        };
        for motion in motions {
            for tick in (100..2000).step_by(37) {
                let stopped = motion.at(tick, &paths);
                let found = motion.nearest(stopped, &paths);
                assert!(is_near(found, stopped), "{motion:?} at {tick}");
            }
        }
        // It never came that far.
        let opens = turn(0.0, FRAC_PI_2);
        let beyond = turn(0.0, 2.5).end(&paths);
        assert!(is_near(opens.nearest(beyond, &paths), opens.end(&paths)));
        let before = turn(0.0, -0.5).end(&paths);
        assert!(is_near(opens.nearest(before, &paths), Pose::HOME));
        let first: Motion = follow(10.0, 20.0).into();
        let beyond = Motion::from(follow(10.0, 30.0)).end(&paths);
        assert!(is_near(first.nearest(beyond, &paths), first.end(&paths)));
    }

    #[test]
    fn a_hill_tilts_only_what_faces_everywhere() {
        let points = [0.0, 20.0].map(|x| Point {
            place: Vec3::new(x, 0.0, x / 2.0),
            radius: None,
        });
        let more = Point {
            place: Vec3::new(40.0, 0.0, 10.0),
            radius: Some(3.0),
        };
        let path = Path::new(&[points[0], points[1], more], false).unwrap();
        let end = path.length();
        let paths: Paths = [path].into_iter().collect();
        for (faces, up) in [
            (Faces::Nowhere, 0.0),
            (Faces::Sides, 0.0),
            (Faces::Everywhere, -0.4636),
        ] {
            let follow = Follow {
                to: end,
                faces,
                ..around()
            };
            let ahead = Motion::from(follow).end(&paths).turn() * Vec3::X;
            assert!((ahead.z.asin() - up).abs() < 1e-3, "{faces:?}: {ahead}");
        }
    }

    #[test]
    fn what_tumbles_goes_evenly_and_ends_exactly() {
        let middle = Vec3::new(4.0, 1.0, 0.5);
        let pose = |place, angle| Pose::new(place, Quat::from_rotation_x(angle), middle).unwrap();
        let (from, to) = (pose(Vec3::X, 0.3), pose(Vec3::X * 3.0, 1.3));
        let motion = Motion::tumbling(from, to, 100, 20).unwrap();
        let at = |tick| motion.at(tick, &none());
        assert_eq!((at(90), at(100)), (from, from));
        assert_eq!((at(120), at(u32::MAX)), (to, to));
        let half = at(110);
        assert!((half.place().x - 2.0).abs() < 1e-5);
        assert!(half.turn().angle_between(Quat::from_rotation_x(0.8)) < 1e-3);
        assert!(!motion.has_arrived(119) && motion.has_arrived(120));
        assert_eq!(motion.since(119, &none()), motion);
        assert_eq!(motion.since(120, &none()), Motion::still(to));
        // Another pivot is no other way.
        let same = Motion::tumbling(from, to.around(Vec3::ZERO), 100, 20).unwrap();
        let end = same.end(&none()).apply(Vec3::ONE);
        assert!(end.distance(to.apply(Vec3::ONE)) < 1e-5);
        assert_eq!(Motion::tumbling(from, to, 100, 0), None);
        for (to, turn) in [
            (Vec3::NAN, Quat::IDENTITY),
            (Vec3::splat(1e9), Quat::IDENTITY),
            (Vec3::X, Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)),
            (Vec3::X, Quat::IDENTITY * f32::NAN),
        ] {
            let way = Way::Tumble(Tumble {
                from,
                to,
                turn,
                start: 1,
                ticks: 2,
            });
            assert_eq!(Motion::checked(way), None);
        }
    }

    #[test]
    fn no_number_leads_out_of_reach() {
        let bad = [f32::NAN, f32::INFINITY, -1e30, 1.0, 0.0, 1e-30, 1e30];
        let paths = oval();
        let check = |motion: Motion| {
            for tick in [0, 100, 5000, u32::MAX - 5, u32::MAX] {
                let pose = motion.at(tick, &paths);
                assert!(pose.place().is_finite() && pose.turn().is_normalized());
                assert!(pose.place().abs().max_element() <= MAX_PLACE);
            }
            assert_eq!(Motion::checked(motion.way()), Some(motion));
        };
        for a in bad {
            for b in bad {
                check(Motion::line(Pose::HOME, Vec3::splat(a), u32::MAX - 5, b));
                let turn = Turn {
                    base: Pose::HOME,
                    axis: Vec3::Y,
                    from: 0.5,
                    to: a,
                    start: 5,
                    speed: b,
                };
                if let Some(motion) = Motion::turning(turn) {
                    check(motion);
                }
                for c in bad {
                    check(Motion::from(Follow {
                        home: a.into(),
                        from: b.into(),
                        to: c.into(),
                        enter: a,
                        speed: b,
                        gain: c,
                        axles: b,
                        ..around()
                    }));
                }
            }
        }
        let line = |to, ticks| Motion::new(Vec3::ZERO, to, 5, ticks);
        assert_eq!(line(Vec3::X, 0), None);
        assert_eq!(line(Vec3::NAN, 1), None);
        assert_eq!(Motion::new(Vec3::splat(3000.0), Vec3::ZERO, 5, 1), None);
        let wrong = Follow {
            speed: 5.0,
            ..around()
        };
        assert_eq!(Motion::checked(Way::Follow(wrong)), None);
    }
}
