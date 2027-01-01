// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The statements that follow a path: a rectangle that is drawn along it, such as a
//! rail or a road, and something that is there again and again, such as sleepers.
//!
//! Whatever is drawn along a path is cut across it, always upright and at the same
//! places whatever its size is. So neighbours along the path share a whole face, and so
//! do a road and the kerb beside it.

use crate::shapes::{Options, Outline, Rotation, repeated_box};
use crate::{Mistake, need};
use glam::{DVec2, DVec3, Vec3, Vec4};
use map_api::*;
use paths::{Part, Path};
use std::borrow::Cow;
use std::f32::consts::TAU;
use std::f64::consts::FRAC_PI_2;

/// Flat pieces for each quarter of a circle.
pub const MAX_SIDES: usize = 128;
/// The furthest `from` and `to`, in metres.
pub const MAX_ALONG: f32 = 10_000.0;
pub const MIN_EVERY: f32 = 0.05;
/// How far a flat piece may be from the curve of its path, in metres.
const OFF: f64 = 0.02;
const FEWEST_SIDES: f64 = 4.0;
/// The steepest way, in degrees. Something upright has hardly any thickness there.
const MAX_SLOPE: f32 = 80.0;
/// The shortest part of a path that can have something, in metres.
const SHORTEST: f64 = 0.02;
/// Cuts closer than this become one if they also look the same way, up to this cosine.
const NEAR: f64 = 0.01;
const SAME_WAY: f64 = 0.9998;
/// How far an end is moved to a cut that is there anyway, in metres.
const SNAP: f64 = 0.005;
/// How short a side of a piece can be, in metres.
const NARROW: f64 = 1e-3;
/// Corners that are less off a plane are in it, in metres.
const FLAT: f64 = 2.5e-4;
/// It looks round if no piece turns further.
const SMOOTH_TURN: f32 = TAU / 8.0 + 1e-4;

/// The sides, as seen by someone who goes along the path: `+x` is where that leads, and
/// `+y` is to the left.
const RIGHT: &str = "-y";
const LEFT: &str = "+y";
const ABOVE: &str = "+z";
const BELOW: &str = "-z";
const START: &str = "-x";
const END: &str = "+x";

/// Where a path is cut across.
#[derive(Clone, Copy)]
struct Cut {
    distance: f64,
    place: DVec3,
    /// Where the path leads, 1 long.
    forward: DVec3,
    /// Level, and 1 long unless it is between two others.
    left: DVec3,
}

impl Cut {
    fn at(path: &Path, distance: f64) -> Result<Self, Mistake> {
        let spot = path.at(distance);
        let forward = spot.direction.as_dvec3();
        let level = forward.truncate().length();
        if level < f64::from(libm::cosf(MAX_SLOPE.to_radians())) {
            return Err(Mistake::new(
                format!(
                    "{distance:.1} m after its start, the path is steeper than {MAX_SLOPE} degrees"
                ),
                "make the path less steep there, or use only the parts before and after it with from and to",
            ));
        }
        Ok(Self {
            distance,
            place: spot.place.as_dvec3(),
            forward,
            left: DVec3::new(-forward.y, forward.x, 0.0) / level,
        })
    }

    /// On the straight line between two others.
    fn between(a: &Self, b: &Self, distance: f64) -> Self {
        let part = (distance - a.distance) / (b.distance - a.distance);
        Self {
            distance,
            place: a.place.lerp(b.place, part),
            forward: a.forward.lerp(b.forward, part).normalize_or(a.forward),
            left: a.left.lerp(b.left, part),
        }
    }

    fn is_near(&self, other: &Self) -> bool {
        other.distance - self.distance < NEAR && self.forward.dot(other.forward) > SAME_WAY
    }
}

/// How many pieces a part of a path has.
fn pieces(part: &Part, sides: Option<usize>) -> usize {
    let Some(bend) = part.bend else {
        return 1;
    };
    let quarter = sides.map_or_else(
        || {
            // The middle of a piece is off by its angle squared, times the radius, by 8.
            let sides = (FRAC_PI_2 / (8.0 * OFF / bend.radius).sqrt()).ceil();
            sides.clamp(FEWEST_SIDES, MAX_SIDES as f64)
        },
        |sides| sides as f64,
    );
    // Rounding must not add a piece to a quarter of a circle.
    ((quarter * bend.angle / FRAC_PI_2 - 1e-6).ceil() as usize).max(1)
}

/// The part of the path that a statement asks for.
fn range(
    [from, to]: [Option<f32>; 2],
    NamedPath { name, path, .. }: &NamedPath,
) -> Result<[f64; 2], Mistake> {
    let length = path.length();
    let given = |distance: Option<f32>, word: &str| match distance.map(f64::from) {
        // Nobody writes all digits of a length.
        Some(distance) if distance > length + NEAR => Err(Mistake::new(
            format!("{word} is {distance} m, but the path {name:?} ends after {length:.2} m"),
            "leave it out to go on to the end",
        )),
        distance => Ok(distance.map(|distance| distance.min(length))),
    };
    let from = given(from, "from")?.unwrap_or(0.0);
    let to = given(to, "to")?.unwrap_or(length);
    if to - from < SHORTEST.min(length) {
        return Err(format!("to must be at least {SHORTEST} m more than from").into());
    }
    Ok([from, to])
}

/// All cuts from one end of this part of the path to the other.
fn cuts(
    path: &Path,
    sides: Option<usize>,
    [from, to]: [f64; 2],
    options: &Options,
) -> Result<Vec<Cut>, Mistake> {
    let end = |part: &Part| part.start + part.length;
    let parts = path.parts().iter();
    let parts = parts.filter(|part| part.start < to && end(part) > from);
    // A hostile path could need a lot of memory.
    let needed = parts.clone().map(|part| pieces(part, sides)).sum();
    options.check_room(needed)?;
    let mut cuts: Vec<Cut> = Vec::with_capacity(needed + 1);
    let mut last = 0.0;
    for part in parts {
        let count = pieces(part, sides);
        let step = part.length / count as f64;
        for i in 0..count {
            let cut = Cut::at(path, part.start + step * i as f64)?;
            if part.bend.is_some() {
                Cut::at(path, part.start + step * (i as f64 + 0.5))?;
            }
            if cuts.last().is_none_or(|last| !last.is_near(&cut)) {
                cuts.push(cut);
            }
        }
        last = end(part);
    }
    let last = Cut::at(path, last)?;
    while cuts.len() > 1 && cuts.last().is_some_and(|cut| cut.is_near(&last)) {
        cuts.pop();
    }
    cuts.push(last);

    // On the straight lines between them, so that it stays beside what goes on.
    let at = |distance: f64| {
        let same = cuts
            .iter()
            .find(|cut| (cut.distance - distance).abs() < SNAP);
        same.copied().unwrap_or_else(|| {
            let next = cuts.partition_point(|cut| cut.distance <= distance);
            let next = next.clamp(1, cuts.len() - 1);
            Cut::between(&cuts[next - 1], &cuts[next], distance)
        })
    };
    let (first, last) = (at(from), at(to));
    let inside = |cut: &&Cut| cut.distance > first.distance && cut.distance < last.distance;
    let inner = cuts.iter().filter(inside).copied();
    Ok([first].into_iter().chain(inner).chain([last]).collect())
}

pub fn sweep(options: &Options) -> Result<Vec<Brush>, Mistake> {
    let on = need(options.path, "the name of the path")?;
    let range = range([options.from, options.to], on)?;
    let cuts = cuts(&on.path, options.sides, range, options)?;
    let (min, max) = options.bounds()?;
    options.check_sides(&[LEFT, RIGHT, ABOVE, BELOW, START, END])?;
    let turns = cuts
        .windows(2)
        .map(|two| two[0].forward.dot(two[1].forward));
    let turn = libm::acosf(turns.fold(1.0, f64::min).max(-1.0) as f32);
    let profile = Profile {
        options,
        min,
        max,
        loop_length: on.path.is_closed().then(|| on.path.length()),
        is_smooth: options.smooth.unwrap_or(turn <= SMOOTH_TURN),
    };
    let mut brushes = Vec::with_capacity(cuts.len());
    for two in cuts.windows(2) {
        let ends = [two[0], two[1]];
        profile.check(&on.path, &ends)?;
        profile.piece(&ends, &mut brushes)?;
    }
    options.check_room(brushes.len())?;
    Ok(brushes)
}

/// The rectangle that is drawn along a path.
struct Profile<'a> {
    options: &'a Options<'a>,
    /// To the left, and up. X means nothing.
    min: Vec3,
    max: Vec3,
    /// Of a path that is closed.
    loop_length: Option<f64>,
    is_smooth: bool,
}

/// A corner of a piece.
#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    /// 0 for the first cut, and 1 for the second.
    end: usize,
    /// To the left, and up.
    y: f32,
    z: f32,
}

impl Profile<'_> {
    /// Both sides of a piece must lead from its first cut to its second one.
    fn check(&self, path: &Path, [a, b]: &[Cut; 2]) -> Result<(), Mistake> {
        let way = (b.place - a.place).truncate();
        let across = [a.left, b.left].map(DVec3::truncate);
        let turn = across[1] - across[0];
        let mut larger = 0.0f64;
        let mut inside = 0.0f32;
        for y in [self.min.y, self.max.y] {
            for left in across {
                let along = -left.perp_dot(way);
                let left_over = along - left.perp_dot(turn) * f64::from(y);
                if left_over < NARROW {
                    // Twice as much is left with a radius that is this much larger.
                    let by = (along - left_over + 2.0 * NARROW) / along;
                    larger = larger.max(if along > 0.0 { by } else { f64::INFINITY });
                    inside = inside.max(y.abs());
                }
            }
        }
        if larger == 0.0 {
            return Ok(());
        }
        let middle = (a.distance + b.distance) / 2.0;
        let mut parts = path.parts().iter().rev();
        let part = parts.find(|part| part.start <= middle);
        let Some((part, bend)) = part.and_then(|part| Some((part, part.bend?))) else {
            return Err(Mistake::new(
                format!(
                    "{middle:.1} m after its start, the path turns too sharply for something so \
                     wide"
                ),
                "give the path a larger bend there, or make this narrower",
            ));
        };
        let needed = f64::from(inside) * tightness(path, part);
        let by_piece = Some(bend.radius * larger).filter(|radius| radius.is_finite());
        let radius = needed.max(by_piece.unwrap_or(0.0));
        let (point, radius) = (bend.point + 1, (radius * 100.0).ceil() / 100.0 + 0.01);
        Err(Mistake::new(
            format!(
                "the bend at point {point} of the path is too tight for something that reaches \
                 {inside} m to its inside"
            ),
            format!(
                "write a radius of {radius:.2} or more after point {point} of the path, or make \
                 this narrower"
            ),
        ))
    }

    /// Adds the shape between two cuts. In a bend that also climbs, its upper side would be
    /// twisted, so there it is two shapes that meet between opposite corners.
    fn piece(&self, cuts: &[Cut; 2], brushes: &mut Vec<Brush>) -> Result<(), Mistake> {
        let corner = |end: usize, y: f32, z: f32| {
            let Cut { place, left, .. } = cuts[end];
            let at = place + left * f64::from(y) + DVec3::Z * f64::from(z);
            let at = at.as_vec3();
            Corner { at, end, y, z }
        };
        let (min, max) = (self.min, self.max);
        // The upper and lower corners at a line that stands on the path.
        let edge = |end, y| [corner(end, y, max.z), corner(end, y, min.z)];
        let [[r0, r0_low], [l0, l0_low]] = [min.y, max.y].map(|y| edge(0, y));
        let [[r1, r1_low], [l1, l1_low]] = [min.y, max.y].map(|y| edge(1, y));
        let right = (Some(RIGHT), vec![r0_low, r1_low, r1, r0]);
        let left = (Some(LEFT), vec![l1_low, l0_low, l0, l1]);
        let start = (Some(START), vec![l0_low, r0_low, r0, l0]);
        let end = (Some(END), vec![r1_low, l1_low, l1, r1]);
        if cuts[0].left == cuts[1].left {
            let above = (Some(ABOVE), vec![r0, r1, l1, l0]);
            let below = (Some(BELOW), vec![l0_low, l1_low, r1_low, r0_low]);
            brushes.push(self.brush(cuts, vec![right, left, start, end, above, below])?);
            return Ok(());
        }
        // Each triangle has its own part of the picture, so that it goes on at both ends.
        let above = [vec![r0, r1, l1], vec![r0, l1, l0]].map(|c| (Some(ABOVE), c));
        let below = [vec![r0_low, l1_low, r1_low], vec![r0_low, l0_low, l1_low]];
        let below = below.map(|corners| (Some(BELOW), corners));
        let ([above, above_left], [below, below_left]) = (above, below);
        let [a, b, c, d] = [r0, r1, l1, l0].map(|corner| corner.at.as_dvec3());
        let normal = (b - a).cross(c - a).normalize_or(DVec3::Z);
        if normal.dot(d - a).abs() < FLAT {
            let faces = vec![
                right, left, start, end, above, above_left, below, below_left,
            ];
            brushes.push(self.brush(cuts, faces)?);
            return Ok(());
        }
        let between = (None, vec![l1_low, r0_low, r0, l1]);
        let back = (None, vec![r0_low, l1_low, l1, r0]);
        brushes.push(self.brush(cuts, vec![left, start, above_left, below_left, back])?);
        brushes.push(self.brush(cuts, vec![right, end, above, below, between])?);
        Ok(())
    }

    fn brush(
        &self,
        cuts: &[Cut; 2],
        faces: Vec<(Option<&'static str>, Vec<Corner>)>,
    ) -> Result<Brush, Mistake> {
        let outlines = faces.iter().map(|(side, corners)| {
            let (texture, _) = self.options.side(*side);
            let (u, v) = self.paint(cuts, *side, corners);
            let normals = corners.iter().map_while(|corner| {
                let Cut { forward, left, .. } = cuts[corner.end];
                let normal = match (*side)? {
                    LEFT => left,
                    RIGHT => -left,
                    ABOVE => forward.cross(left),
                    BELOW => left.cross(forward),
                    _ => return None,
                };
                Some(normal.as_vec3())
            });
            Outline {
                corners: corners.iter().map(|corner| corner.at).collect(),
                texture,
                normals: normals.collect(),
                u,
                v,
            }
        });
        let outlines: Vec<Outline> = outlines.collect();
        let mut brush = self.options.brush(Vec3::ZERO, &outlines, self.is_smooth)?;
        let mut names = faces.iter().map(|(side, _)| side.map(Cow::Borrowed));
        brush.name_sides(|_| names.next().flatten());
        Ok(brush)
    }

    /// The picture goes on along the path on all sides, and stands upright on the walls.
    fn paint(&self, cuts: &[Cut; 2], side: Option<&str>, corners: &[Corner]) -> (Vec4, Vec4) {
        let (_, lay) = self.options.side(side);
        let tile = lay.tile.as_dvec2();
        // Whole copies go around a path that is closed.
        let tile_along = self
            .loop_length
            .map_or(tile.x, |length| length / (length / tile.x).round().max(1.0));
        // Large numbers have too few digits left, and whole copies less look the same.
        let start = (cuts[0].distance / tile_along).floor() * tile_along;
        let place = |value: f64, low: f64, high: f64, tile: f64| match lay.fit {
            true => (value - low) / (high - low),
            false => value / tile,
        };
        let (min, max) = (self.min.as_dvec3(), self.max.as_dvec3());
        let opposite = |place: f64| if lay.fit { 1.0 - place } else { -place };
        let coordinates = |corner: &Corner| {
            let [from, to] = [0, 1].map(|end: usize| cuts[end].distance - start);
            let along = place([from, to][corner.end], from, to, tile_along);
            let across = |tile| place(corner.y.into(), min.y, max.y, tile);
            let down = opposite(place(corner.z.into(), min.z, max.z, tile.y));
            let (u, v) = match side {
                Some(LEFT) => (opposite(along), down),
                Some(ABOVE) => (along, opposite(across(tile.y))),
                Some(BELOW) => (along, across(tile.y)),
                Some(START) => (opposite(across(tile.x)), down),
                Some(END) => (across(tile.x), down),
                _ => (along, down),
            };
            DVec2::new(u, v) + lay.shift.as_dvec2()
        };
        let places = [0, 1, 2].map(|i| corners[i].at.as_dvec3());
        let coordinates = [0, 1, 2].map(|i| coordinates(&corners[i]));
        let axis = |i: usize| through(places, coordinates.map(|c| c[i]));
        (axis(0), axis(1))
    }
}

/// How many times as large the radius of a bend must be as something reaches to its inside.
/// It is 1 for a level bend. One that climbs turns faster where it is steep.
fn tightness(path: &Path, bend: &Part) -> f64 {
    const STEPS: u32 = 64;
    let direction = |step: u32| {
        let distance = bend.start + bend.length * f64::from(step) / f64::from(STEPS);
        path.at(distance).direction.as_dvec3()
    };
    let axis = direction(0).cross(direction(STEPS / 2)).normalize_or_zero();
    let level = (0..STEPS).map(|step| direction(step).truncate().length());
    axis.z.abs() / level.fold(1.0, f64::min).powi(3)
}

/// The texture coordinate that has these values at three places, and only changes along
/// their plane.
fn through([a, b, c]: [DVec3; 3], [at_a, at_b, at_c]: [f64; 3]) -> Vec4 {
    let normal = (b - a).cross(c - a);
    let along_b = (c - a).cross(normal) * (at_b - at_a);
    let along_c = normal.cross(b - a) * (at_c - at_a);
    let along = (along_b + along_c) / normal.length_squared();
    along.extend(at_a - along.dot(a)).as_vec4()
}

/// The distances at which something is there again and again: as evenly as possible, and
/// at both ends unless the path goes on there. `check` gets how many there are.
pub(crate) fn places(
    on: &NamedPath,
    ends: [Option<f32>; 2],
    every: Option<f32>,
    check: impl FnOnce(usize) -> Result<(), Mistake>,
) -> Result<Vec<f64>, Mistake> {
    let every = f64::from(need(every, "every")?);
    let [from, to] = range(ends, on)?;
    let steps = ((to - from) / every).round();
    let is_loop = on.path.is_closed() && from == 0.0 && to == on.path.length();
    let count = if is_loop { steps.max(1.0) } else { steps + 1.0 } as usize;
    check(count)?;
    let step = (to - from) / steps.max(1.0);
    Ok((0..count).map(|i| from + step * i as f64).collect())
}

/// Turns something from +X to where the path leads, without leaning to a side.
pub(crate) fn rotation(path: &Path, distance: f64) -> Result<(Vec3, Rotation), Mistake> {
    let cut = Cut::at(path, distance)?;
    Ok((cut.place.as_vec3(), Rotation::towards(cut.forward)))
}

pub fn repeat(options: &Options) -> Result<Vec<Brush>, Mistake> {
    let on = need(options.path, "the name of the path")?;
    let ends = [options.from, options.to];
    let places = places(on, ends, options.every, |count| options.check_room(count))?;
    let boxes = places.into_iter().map(|distance| {
        let (place, rotation) = rotation(&on.path, distance)?;
        repeated_box(options, &rotation, place)
    });
    boxes.collect()
}
