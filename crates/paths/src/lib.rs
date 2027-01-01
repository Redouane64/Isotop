// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Paths that something can follow at an even speed: straight from point to point, with
//! each corner rounded by a part of a circle. A corner lies in the plane of its three
//! points, so paths can also go up and down.
//!
//! `f64::sin` differs between systems, and maps must not, so this uses `libm`.

use glam::{DVec3, Vec3};
use std::fmt;
use std::sync::Arc;

/// Points of a path next to each other must be this far apart, in metres.
pub const MIN_APART: f32 = 0.01;
/// The smallest radius that a point can ask for, in metres.
pub const MIN_RADIUS: f32 = 0.01;
/// The sharpest corner, in degrees. At 180, a path would go back the way it came.
pub const MAX_TURN: f64 = 175.0;
/// Points with a smaller turn between them, in radians, are in one line.
const STRAIGHT: f64 = 1e-4;
/// How much more room corners can take than there is, in metres, because the numbers of
/// a map are rounded. They get that much smaller.
const SLACK: f64 = 1e-3;
/// Two paths that are closer than this, in metres, are the same there.
const SAME: f64 = 0.01;
/// The cosine of the largest angle between them, half a degree.
const SAME_WAY: f64 = 0.99996;
/// No part of two paths that is shorter than this, in metres, is compared on its own.
const SHORT: f64 = 1e-3;
/// A straight part shorter than this is left out.
const NOTHING: f64 = 1e-6;

/// A corner of a path, or one of its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub place: Vec3,
    /// Of the bend here. Without one, it is as large as fits if each corner uses up to
    /// half of the way to the points beside it. Means nothing where there is no corner.
    pub radius: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    points: Vec<Point>,
    parts: Vec<Part>,
    is_closed: bool,
}

/// All paths of a map, by their number, with their names. Copies share them.
#[derive(Clone, Debug, Default)]
pub struct Paths(Arc<[(String, Path)]>);

impl FromIterator<(String, Path)> for Paths {
    fn from_iter<T: IntoIterator<Item = (String, Path)>>(paths: T) -> Self {
        Self(paths.into_iter().collect())
    }
}

/// Without names.
impl FromIterator<Path> for Paths {
    fn from_iter<T: IntoIterator<Item = Path>>(paths: T) -> Self {
        let paths = paths.into_iter();
        paths.map(|path| (String::new(), path)).collect()
    }
}

impl Paths {
    pub fn get(&self, number: u16) -> Option<&Path> {
        self.0.get(usize::from(number)).map(|(_, path)| path)
    }

    /// Empty if there is no such path.
    pub fn name(&self, number: u16) -> &str {
        let found = self.0.get(usize::from(number));
        found.map_or("", |(name, _)| name)
    }

    /// The path with this name, and its number. An empty name finds nothing.
    pub fn find(&self, name: &str) -> Option<(u16, &Path)> {
        let number = self.0.iter().position(|(other, _)| other == name)?;
        let number = u16::try_from(number).ok().filter(|_| !name.is_empty())?;
        Some((number, self.get(number)?))
    }
}

/// A straight piece of a path, or a bend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// The distance on the path where it begins.
    pub start: f64,
    pub length: f64,
    /// None if it is straight.
    pub bend: Option<Bend>,
    from: DVec3,
    /// Where it leads at its start, 1 long.
    forward: DVec3,
}

/// A part of a circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    /// Which of the points it is at. They count from 0.
    pub point: usize,
    pub radius: f64,
    /// How far it turns, in radians.
    pub angle: f64,
    /// From its start to the middle of the circle, 1 long.
    inward: DVec3,
}

/// Where something on a path is, and where the path leads there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub place: Vec3,
    /// 1 long.
    pub direction: Vec3,
}

/// The line from one point to the next.
struct Way {
    forward: DVec3,
    length: f64,
}

/// How a path turns at a point. All 0 where it doesn't.
#[derive(Clone, Copy, Default)]
struct Corner {
    angle: f64,
    inward: DVec3,
    /// How much of the ways on both sides the bend takes, for each metre of its radius.
    share: f64,
    /// The same for its real radius.
    reach: f64,
    has_radius: bool,
}

impl Path {
    pub fn new(points: &[Point], is_closed: bool) -> Result<Self, Error> {
        let count = points.len();
        if count < if is_closed { 3 } else { 2 } {
            return Err(Error::TooFew { is_closed });
        }
        for (point, Point { place, radius }) in points.iter().enumerate() {
            if !place.is_finite() {
                return Err(Error::NotFinite { point });
            }
            if radius.is_some_and(|radius| !radius.is_finite() || radius < MIN_RADIUS) {
                return Err(Error::WrongRadius { point });
            }
        }
        let place = |i: usize| points[i].place.as_dvec3();
        let ways = (0..if is_closed { count } else { count - 1 }).map(|i| {
            let next = (i + 1) % count;
            let way = place(next) - place(i);
            let length = way.length();
            if length < f64::from(MIN_APART) {
                return Err(Error::SamePlace { points: [i, next] });
            }
            let forward = way / length;
            Ok(Way { forward, length })
        });
        let ways: Vec<Way> = ways.collect::<Result<_, _>>()?;
        let mut corners = corners(points, &ways, is_closed)?;
        fit(&mut corners, &ways)?;

        let mut parts = Vec::with_capacity(2 * ways.len());
        let mut start = 0.0;
        for (i, &Way { forward, length }) in ways.iter().enumerate() {
            let next = (i + 1) % count;
            let (before, corner) = (corners[i], corners[next]);
            let straight = Part {
                start,
                length: length - before.reach - corner.reach,
                bend: None,
                from: place(i) + forward * before.reach,
                forward,
            };
            if straight.length > NOTHING {
                start += straight.length;
                parts.push(straight);
            }
            if corner.angle > 0.0 {
                let radius = corner.reach / corner.share;
                let bend = Part {
                    start,
                    length: radius * corner.angle,
                    bend: Some(Bend {
                        point: next,
                        radius,
                        angle: corner.angle,
                        inward: corner.inward,
                    }),
                    from: place(next) - forward * corner.reach,
                    forward,
                };
                start += bend.length;
                parts.push(bend);
            }
        }
        Ok(Self {
            points: points.to_vec(),
            parts,
            is_closed,
        })
    }

    /// As they were given. A path cuts the corners at them.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// In their order, each where the one before ends. A closed path begins right after
    /// the bend at its first point.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn is_closed(&self) -> bool {
        self.is_closed
    }

    /// In metres. A distance has all digits, because a path can be thousands of
    /// kilometres long.
    pub fn length(&self) -> f64 {
        self.parts
            .last()
            .map_or(0.0, |part| part.start + part.length)
    }

    /// From where to where the middle of something can go that touches the path at two
    /// places, `axles` apart. `None` for a closed path, where it can go on and on. What is
    /// longer than the path stays in its middle.
    pub fn room(&self, axles: f64) -> Option<(f64, f64)> {
        let (half, middle) = (axles / 2.0, self.length() / 2.0);
        (!self.is_closed).then(|| (half.min(middle), (self.length() - half).max(middle)))
    }

    /// What is this far from the start. A closed path goes on and on, in both directions,
    /// and an open one stops at its ends.
    pub fn at(&self, distance: f64) -> Spot {
        let (place, direction) = self.exactly_at(distance);
        Spot {
            place: place.as_vec3(),
            direction: direction.as_vec3(),
        }
    }

    fn exactly_at(&self, distance: f64) -> (DVec3, DVec3) {
        let distance = match self.is_closed {
            true => distance.rem_euclid(self.length()),
            false => distance.clamp(0.0, self.length()),
        };
        let distance = if distance.is_nan() { 0.0 } else { distance };
        let next = self.parts.partition_point(|part| part.start <= distance);
        let part = &self.parts[next.saturating_sub(1)];
        part.at(distance - part.start)
    }

    /// The distance on the path that is nearest to a place. The first one if there are
    /// several. It looks at all parts, so it takes longer than `at`.
    pub fn nearest(&self, place: Vec3) -> f64 {
        if !place.is_finite() {
            return 0.0;
        }
        let place = place.as_dvec3();
        let nearest = self.parts.iter().map(|part| {
            let along = part.nearest(place);
            (part.at(along).0.distance_squared(place), part.start + along)
        });
        let nearest = nearest.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map_or(0.0, |(_, distance)| distance)
    }

    /// The distance on another path of what is at a distance on this one. `None` unless
    /// both are the same, and lead the same way, everywhere from `from` to `to` on this
    /// one. So something that reaches from there to there can change to the other path
    /// without a jerk.
    pub fn shared(&self, other: &Self, distance: f64, (from, to): (f64, f64)) -> Option<f64> {
        let (from, to) = match self.is_closed {
            true => (from, to),
            false => (from.max(0.0), to.min(self.length())),
        };
        // What is longer than its round is on no piece of it.
        let is_piece = distance.is_finite() && (0.0..=self.length()).contains(&(to - from));
        if !is_piece {
            return None;
        }
        let (place, direction) = self.exactly_at(distance);
        let mut near: Vec<(f64, f64)> = other
            .parts
            .iter()
            .filter_map(|part| {
                let along = part.nearest(place);
                let (there, way) = part.at(along);
                let is_same = there.distance(place) < SAME && way.dot(direction) > SAME_WAY;
                is_same.then(|| (there.distance(place), part.start + along))
            })
            .collect();
        // Several if the other path crosses itself here, or passes here more than once.
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut near = near.into_iter().map(|(_, there)| there);
        near.find(|there| self.is_same(other, there - distance, from, to))
    }

    /// Whether this path, from one distance to another, is the same as another path that
    /// far further along it. Two straight pieces or parts of a circle are if their ends and
    /// their middles are.
    fn is_same(&self, other: &Self, further: f64, from: f64, to: f64) -> bool {
        let agree = |distance: f64| {
            let (here, way) = self.exactly_at(distance);
            let (there, other_way) = other.exactly_at(distance + further);
            here.distance(there) < SAME && way.dot(other_way) > SAME_WAY
        };
        let mut at = from;
        while at < to {
            let next = self
                .next_part(at)
                .min(other.next_part(at + further) - further);
            let next = next.max(at + SHORT).min(to);
            if !agree(at) || !agree((at + next) / 2.0) {
                return false;
            }
            at = next;
        }
        agree(to)
    }

    /// Where the next part begins after a distance. Infinitely far after the last one of an
    /// open path.
    fn next_part(&self, distance: f64) -> f64 {
        let (round, along) = match self.is_closed {
            true => {
                let along = distance.rem_euclid(self.length());
                (distance - along, along)
            }
            false => (0.0, distance),
        };
        let next = self.parts.partition_point(|part| part.start <= along);
        match self.parts.get(next) {
            Some(part) => round + part.start,
            None if self.is_closed => round + self.length(),
            None => f64::INFINITY,
        }
    }
}

impl Part {
    /// The place and direction this far after its start.
    fn at(&self, along: f64) -> (DVec3, DVec3) {
        let Some(Bend { radius, inward, .. }) = self.bend else {
            return (self.from + self.forward * along, self.forward);
        };
        let (sin, cos) = libm::sincos(along / radius);
        // 1 - cos, with all digits also where a large circle has hardly turned.
        let half = libm::sin(along / radius / 2.0);
        let aside = 2.0 * half * half;
        let place = self.from + (self.forward * sin + inward * aside) * radius;
        (place, self.forward * cos + inward * sin)
    }

    /// How far after its start it is nearest to a place.
    fn nearest(&self, place: DVec3) -> f64 {
        let way = place - self.from;
        let Some(Bend { radius, inward, .. }) = self.bend else {
            return way.dot(self.forward).clamp(0.0, self.length);
        };
        let angle = libm::atan2(way.dot(self.forward), radius - way.dot(inward));
        let along = angle * radius;
        if (0.0..=self.length).contains(&along) {
            return along;
        }
        let far = |along| self.at(along).0.distance_squared(place);
        if far(self.length) < far(0.0) {
            self.length
        } else {
            0.0
        }
    }
}

fn corners(points: &[Point], ways: &[Way], is_closed: bool) -> Result<Vec<Corner>, Error> {
    let count = points.len();
    let corners = points.iter().enumerate().map(|(i, point)| {
        if !is_closed && (i == 0 || i == count - 1) {
            return Ok(Corner::default());
        }
        let (before, after) = (&ways[(i + count - 1) % count], &ways[i]);
        let sin = before.forward.cross(after.forward).length();
        let cos = before.forward.dot(after.forward);
        let angle = libm::atan2(sin, cos);
        if angle > MAX_TURN.to_radians() {
            return Err(Error::TurnsBack { point: i });
        }
        if angle < STRAIGHT {
            return Ok(Corner::default());
        }
        // The tangent of half the angle.
        let share = sin / (1.0 + cos);
        let half = before.length.min(after.length) / 2.0;
        Ok(Corner {
            angle,
            inward: (after.forward - before.forward * cos).normalize(),
            share,
            reach: point.radius.map_or(half, |r| f64::from(r) * share),
            has_radius: point.radius.is_some(),
        })
    });
    corners.collect()
}

/// Makes sure that corners beside each other don't overlap.
fn fit(corners: &mut [Corner], ways: &[Way]) -> Result<(), Error> {
    let count = corners.len();
    // The largest radius at a point that leaves the ways on both sides to what else needs
    // them, except the way after `without`.
    let largest = |corners: &[Corner], point: usize, without: Option<usize>| {
        let beside = [((point + count - 1) % count, false), (point, true)];
        let rooms = beside.into_iter().filter_map(|(way, is_after)| {
            let other = (point + if is_after { 1 } else { count - 1 }) % count;
            let length = ways.get(way).filter(|_| Some(way) != without)?.length;
            // A neighbor that takes all of it is another mistake.
            let taken = corners[other].reach;
            Some(if taken < length {
                length - taken
            } else {
                length
            })
        });
        rooms.fold(f64::INFINITY, f64::min) / corners[point].share
    };
    for (i, way) in ways.iter().enumerate() {
        let next = (i + 1) % count;
        let (a, b) = (corners[i], corners[next]);
        let excess = a.reach + b.reach - way.length;
        if excess > SLACK {
            // Those without a radius use at most half, so at least one has it.
            return Err(match (a.has_radius, b.has_radius) {
                (true, true) => Error::TooLargeTogether {
                    points: [i, next],
                    largest: (way.length / (a.share + b.share))
                        .min(largest(corners, i, Some(i)))
                        .min(largest(corners, next, Some(i))),
                },
                (has_radius, _) => {
                    let point = if has_radius { i } else { next };
                    let largest = largest(corners, point, None);
                    Error::TooLarge { point, largest }
                }
            });
        }
        if excess > 0.0 {
            let larger = if a.reach > b.reach { i } else { next };
            corners[larger].reach -= excess;
        }
    }
    Ok(())
}

/// Why points make no path. They count from 0 here, and from 1 in messages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    TooFew {
        is_closed: bool,
    },
    NotFinite {
        point: usize,
    },
    /// It is below `MIN_RADIUS`, or no number.
    WrongRadius {
        point: usize,
    },
    /// Two points next to each other are less than `MIN_APART` apart.
    SamePlace {
        points: [usize; 2],
    },
    /// The corner is sharper than `MAX_TURN`.
    TurnsBack {
        point: usize,
    },
    /// The bend needs more room than its neighbors leave.
    TooLarge {
        point: usize,
        /// The largest radius that fits.
        largest: f64,
    },
    /// The way between two points is too short for the bends at both.
    TooLargeTogether {
        points: [usize; 2],
        /// The largest radius that fits if both have it.
        largest: f64,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::TooFew { is_closed: false } => write!(f, "a path needs at least 2 points"),
            Self::TooFew { is_closed: true } => write!(f, "a closed path needs at least 3 points"),
            Self::NotFinite { point } => write!(f, "point {} is no finite place", point + 1),
            Self::WrongRadius { point } => {
                let point = point + 1;
                write!(
                    f,
                    "the radius at point {point} must be at least {MIN_RADIUS} m"
                )
            }
            Self::SamePlace { points: [a, b] } => {
                write!(f, "points {} and {} are at the same place", a + 1, b + 1)
            }
            Self::TurnsBack { point } => write!(f, "the path turns back at point {}", point + 1),
            Self::TooLarge { point, .. } => {
                write!(f, "the radius at point {} is too large", point + 1)
            }
            Self::TooLargeTogether { points: [a, b], .. } => {
                let (a, b) = (a + 1, b + 1);
                write!(
                    f,
                    "the radii at points {a} and {b} are too large for the way between them"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    /// What to do about it.
    pub fn fix(&self) -> String {
        // Rounded down, so that it fits. `None` if no radius would.
        let rounded = |radius: f64| {
            let radius = (radius * 1000.0).floor() / 1000.0;
            (radius >= f64::from(MIN_RADIUS)).then_some(radius)
        };
        const FURTHER: &str = "move the points further apart";
        match *self {
            Self::TooFew { .. } => "add another point".into(),
            Self::NotFinite { .. } => "give three finite numbers".into(),
            Self::WrongRadius { .. } => "leave the radius out, and it is as large as fits".into(),
            Self::SamePlace { points: [a, b] } if b < a => {
                "leave out the last point, because a closed path goes back to the first by itself"
                    .into()
            }
            Self::SamePlace { .. } => "leave one of them out".into(),
            Self::TurnsBack { .. } => {
                "add a point beside it, so that the path turns around in two corners".into()
            }
            Self::TooLarge { largest, .. } => rounded(largest).map_or(FURTHER.into(), |radius| {
                format!("use a radius of at most {radius}")
            }),
            Self::TooLargeTogether { largest, .. } => rounded(largest)
                .map_or(FURTHER.into(), |radius| {
                    format!("{radius} would fit at both")
                }),
        }
    }
}
