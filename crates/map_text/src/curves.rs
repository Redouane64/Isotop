// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Round shapes: cylinders and cones, spheres, and arches.
//!
//! They are made of flat sides, so each is one or more convex brushes. Neighbours
//! use the very same corners, and their texture goes on from side to side.

use crate::shapes::{Along, Options, Outline};
use crate::{Mistake, need};
use glam::{Vec2, Vec3, Vec4};
use map_api::*;
use std::f32::consts::{PI, TAU};

pub const DEFAULT_SIDES: usize = 12;
pub const MAX_SIDES: usize = MAX_FACES - 2;
/// A curve looks round, unless the map says otherwise, if no side turns further.
const SMOOTH_TURN: f32 = TAU / 8.0 + 1e-4;

/// The box around a round shape, as seen along its axis.
struct Space {
    min: Vec3,
    max: Vec3,
    middle: Vec3,
    /// Right, up, and towards the viewer.
    axes: [Vec3; 3],
    /// From the middle to the sides of the box, along these axes.
    half: Vec3,
}

/// A place on a curve.
#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    /// Where the curve faces. Of any length.
    normal: Vec3,
}

impl Space {
    fn new(options: &Options, axes: [Vec3; 3]) -> Result<Self, String> {
        let (min, max) = options.bounds()?;
        let half = axes.map(|axis| axis.abs().dot(max - min) / 2.0);
        Ok(Self {
            min,
            max,
            middle: (min + max) / 2.0,
            axes,
            half: half.into(),
        })
    }

    fn direction(&self, v: Vec3) -> Vec3 {
        let [right, up, axis] = self.axes;
        right * v.x + up * v.y + axis * v.z
    }

    /// `at` is from the middle, and `normal` along the axes too.
    fn corner(&self, at: Vec3, normal: Vec3) -> Corner {
        Corner {
            at: self.middle + self.direction(at),
            normal: self.direction(normal),
        }
    }

    fn cap(&self, options: &Options, normal: Vec3, corners: Vec<Vec3>) -> Outline {
        let (u, v) = options.lay.flat(normal, (self.min, self.max));
        Outline {
            corners,
            texture: None,
            normals: Vec::new(),
            u,
            v,
        }
    }
}

/// The axes to look along, so that 90 degrees is up for everything that lies. 0 is
/// +X, or +Y for what lies along X.
fn axes(along: Along) -> [Vec3; 3] {
    match along {
        Along::X => [Vec3::Y, Vec3::Z, Vec3::X],
        Along::Y => [Vec3::X, Vec3::Z, Vec3::NEG_Y],
        Along::Z => [Vec3::X, Vec3::Y, Vec3::Z],
    }
}

/// A cut through something round, across its axis.
struct Ring {
    corners: Vec<Corner>,
    /// How far down it is along the surface, in metres, for the texture.
    depth: f32,
}

pub fn cylinder(options: &Options) -> Result<Vec<Brush>, Mistake> {
    let axes = match axes(options.along) {
        // The top is at the higher coordinate.
        [right, up, axis] if axis.y < 0.0 => [-right, up, -axis],
        axes => axes,
    };
    let space = Space::new(options, axes)?;
    let half = space.half;
    let sides = options.sides.unwrap_or(DEFAULT_SIDES);
    let rim = rim(sides);
    // How much narrower it gets with each metre.
    let taper = (1.0 - options.top) / (2.0 * half.z);
    let ring = |height: f32, scale: f32, depth: f32| {
        let corners = rim.iter().map(|&p| {
            let at = p * half.truncate() * scale;
            let normal = p / half.truncate();
            space.corner(at.extend(height), normal.extend(taper))
        });
        Ring {
            corners: corners.collect(),
            depth,
        }
    };
    let slant = Vec2::new(mean_radius(half) * (1.0 - options.top), 2.0 * half.z).length();
    // The texture of an upright one is as high as on the walls around it.
    let end = half.z - space.middle.dot(axes[2]);
    let low = ring(-half.z, 1.0, end);
    let high = ring(half.z, options.top, end - slant);
    let around = ring(0.0, (1.0 + options.top) / 2.0, 0.0).places();
    let around = options.around(&around, options.lay.tile.x, options.lay.shift.x, false);
    Ok(vec![slab(options, &space, &low, &high, &around)?])
}

pub fn sphere(options: &Options) -> Result<Vec<Brush>, Mistake> {
    let space = Space::new(options, axes(Along::Z))?;
    let half = space.half;
    let sides = options.sides.unwrap_or(DEFAULT_SIDES);
    let rim = rim(sides);
    // Even, so that the widest ring is one of them.
    let slabs = 2 * sides.div_ceil(4);
    let mut depth = -space.min.z;
    let mut below = Vec2::NEG_Y;
    let mut rings = Vec::with_capacity(slabs + 1);
    for i in 0..=slabs {
        let at = match i {
            0 => Vec2::NEG_Y,
            _ if 2 * i == slabs => Vec2::X,
            _ if i == slabs => Vec2::Y,
            _ => {
                let (sin, cos) = libm::sincosf(PI * (i as f32 / slabs as f32 - 0.5));
                Vec2::new(cos, sin)
            }
        };
        depth -= ((at - below) * Vec2::new(mean_radius(half), half.z)).length();
        below = at;
        let corners = rim.iter().map(|p| {
            let round = (*p * at.x).extend(at.y);
            space.corner(round * half, round / half)
        });
        rings.push(Ring {
            corners: corners.collect(),
            depth,
        });
    }
    let widest = rings[slabs / 2].places();
    let around = options.around(&widest, options.lay.tile.x, options.lay.shift.x, false);
    let slabs = rings.windows(2);
    slabs
        .map(|two| slab(options, &space, &two[0], &two[1], &around))
        .collect()
}

impl Ring {
    /// All corners, and the first again.
    fn places(&self) -> Vec<Vec3> {
        let corners = self.corners.iter().chain(self.corners.first());
        corners.map(|c| c.at).collect()
    }
}

fn mean_radius(half: Vec3) -> f32 {
    (half.x + half.y) / 2.0
}

/// The corners of a polygon that touches all sides of a box, whose sides are 1 away
/// from the middle. One with an odd number of sides has to be moved for that.
fn rim(sides: usize) -> Vec<Vec2> {
    let corners = (0..sides).map(|k| {
        let (sin, cos) = libm::sincosf(TAU * k as f32 / sides as f32);
        Vec2::new(cos, sin)
    });
    let corners: Vec<Vec2> = corners.collect();
    let low = corners.iter().copied().fold(Vec2::MAX, Vec2::min);
    let high = corners.iter().copied().fold(Vec2::MIN, Vec2::max);
    let fitted = corners
        .iter()
        .map(|p| (*p - low) / (high - low) * 2.0 - 1.0);
    fitted.collect()
}

/// The solid shape between two rings, one of which can be a single point. `around` is
/// the texture coordinate at the left and right of each side.
fn slab(
    options: &Options,
    space: &Space,
    low: &Ring,
    high: &Ring,
    around: &[(f32, f32)],
) -> Result<Brush, Mistake> {
    let axis = space.axes[2];
    let mut faces = Vec::with_capacity(around.len() + 2);
    for (normal, ring) in [(axis, high), (-axis, low)] {
        let mut corners: Vec<Vec3> = ring.corners.iter().map(|c| c.at).collect();
        if corners[0] == corners[1] {
            continue;
        }
        if normal != axis {
            corners.reverse();
        }
        faces.push(space.cap(options, normal, corners));
    }
    let depths = match options.lay.fit {
        true => [1.0, 0.0],
        false => [low, high].map(|ring| ring.depth / options.lay.tile.y),
    };
    let [v_low, v_high] = depths.map(|v| v + options.lay.shift.y);
    let along = |ring: &Ring| axis * axis.dot(ring.corners[0].at);
    let v = between((along(low), v_low), (along(high), v_high));
    for (k, &(u_left, u_right)) in around.iter().enumerate() {
        let next = (k + 1) % around.len();
        let side = [
            low.corners[k],
            low.corners[next],
            high.corners[next],
            high.corners[k],
        ];
        // If one ring is smaller, neighbours only agree on the texture in the middle.
        let u = between(
            ((side[0].at + side[3].at) / 2.0, u_left),
            ((side[1].at + side[2].at) / 2.0, u_right),
        );
        faces.push(curved(&side, u, v));
    }
    let is_smooth = options.is_smooth(TAU / around.len() as f32);
    options.brush(space.middle, &faces, is_smooth)
}

pub fn arch(options: &Options) -> Result<Vec<Brush>, Mistake> {
    let space = Space::new(options, axes(options.along))?;
    let half = space.half;
    let from = need(options.from, "from")?.to_radians();
    let sweep = need(options.to, "to")?.to_radians() - from;
    let thickness = need(options.thickness, "thickness")?;
    let sides = options.sides.unwrap_or(DEFAULT_SIDES);
    if !(0.01..=TAU + 1e-4).contains(&sweep) {
        return Err("to must be 1 to 360 degrees more than from".into());
    }
    if half.x.min(half.y) - thickness < 0.001 {
        let message = "thickness must be less than half of the box".into();
        return Err(Mistake::new(message, "use a cylinder for something solid"));
    }
    let is_ring = sweep > TAU - 1e-4;
    let curve = |half: Vec2, z: f32, sign: f32| -> Vec<Corner> {
        let corner = |k: usize| {
            let k = if is_ring { k % sides } else { k };
            let (sin, cos) = libm::sincosf(from + sweep * k as f32 / sides as f32);
            let round = Vec2::new(cos, sin);
            let normal = round / half * sign;
            space.corner((round * half).extend(z), normal.extend(0.0))
        };
        (0..=sides).map(corner).collect()
    };
    let radii = half.truncate();
    let [outer, inner] = [(radii, 1.0), (radii - thickness, -1.0)]
        .map(|(half_size, sign)| [-half.z, half.z].map(|z| curve(half_size, z, sign)));
    let [outer_paint, inner_paint] = [(&outer, true), (&inner, false)].map(|(rims, is_outer)| {
        let at: Vec<Vec3> = rims[0].iter().map(|c| c.at).collect();
        arch_paint(options, &space, &at, is_outer)
    });
    let pieces = (0..sides).map(|k| {
        let [[a, b], [c, d]] = [&outer, &inner].map(|[low, high]| [low, high]);
        let next = k + 1;
        let axis = space.axes[2];
        let place = |corners: [Corner; 4]| corners.map(|c| c.at).to_vec();
        let end = |corners: [Corner; 4]| {
            let [p, q, r, _] = corners.map(|c| c.at);
            space.cap(
                options,
                (q - p).cross(r - q).normalize_or_zero(),
                place(corners),
            )
        };
        let faces = [
            space.cap(options, axis, place([d[k], b[k], b[next], d[next]])),
            space.cap(options, -axis, place([c[k], c[next], a[next], a[k]])),
            curved(
                &[a[k], a[next], b[next], b[k]],
                outer_paint[k].0,
                outer_paint[k].1,
            ),
            curved(
                &[c[next], c[k], d[k], d[next]],
                inner_paint[k].0,
                inner_paint[k].1,
            ),
            end([a[k], b[k], d[k], c[k]]),
            end([c[next], d[next], b[next], a[next]]),
        ];
        let is_smooth = options.is_smooth(sweep / sides as f32);
        options.brush(space.middle, &faces, is_smooth)
    });
    pieces.collect()
}

/// The texture on each side of an arch, whose corners are `at`. On a wall the
/// picture stands upright. On a vault, up is around the curve, so that rows of bricks
/// run along the vault as on the walls below.
fn arch_paint(options: &Options, space: &Space, at: &[Vec3], is_outer: bool) -> Vec<(Vec4, Vec4)> {
    let bounds = (space.min, space.max);
    let axis = space.axes[2];
    let stands = axis == Vec3::Z;
    let (tile, shift) = (options.lay.tile, options.lay.shift);
    let around = match stands {
        true => options.around(at, tile.x, shift.x, !is_outer),
        false => options.around(at, tile.y, shift.y, true),
    };
    let straight = match (stands, is_outer) {
        (true, _) => options.lay.straight(-axis, tile.y, shift.y, bounds),
        (false, true) => options.lay.straight(-axis, tile.x, shift.x, bounds),
        (false, false) => options.lay.straight(axis, tile.x, shift.x, bounds),
    };
    let sides = at.windows(2).zip(around);
    let sides = sides.map(|(edge, (start, end))| {
        let around = between((edge[0], start), (edge[1], end));
        match stands {
            true => (around, straight),
            false => (straight, around),
        }
    });
    sides.collect()
}

/// One side of a curve. Corners at the same place become one.
fn curved(corners: &[Corner], u: Vec4, v: Vec4) -> Outline {
    let mut face = Outline {
        corners: Vec::with_capacity(corners.len()),
        texture: None,
        normals: Vec::with_capacity(corners.len()),
        u,
        v,
    };
    for &Corner { at, normal } in corners {
        let normal = normal.normalize_or_zero();
        match face.corners.iter().position(|other| *other == at) {
            Some(same) => face.normals[same] += normal,
            None => {
                face.corners.push(at);
                face.normals.push(normal);
            }
        }
    }
    face
}

/// The texture coordinate that has the first value at the first place and the second
/// at the second, and is the same everywhere across.
fn between((a, at_a): (Vec3, f32), (b, at_b): (Vec3, f32)) -> Vec4 {
    let along = (b - a) * ((at_b - at_a) / (b - a).length_squared());
    along.extend(at_a - along.dot(a))
}

impl Options<'_> {
    /// The coordinate of the texture at the start and end of each side of a curve
    /// through these places, by the length of the way. If the curve is closed, whole
    /// copies fit around it, unless not even one does.
    fn around(&self, places: &[Vec3], tile: f32, shift: f32, is_reversed: bool) -> Vec<(f32, f32)> {
        let sides = places.windows(2);
        if self.lay.fit {
            let ends = if is_reversed { (1.0, 0.0) } else { (0.0, 1.0) };
            return sides.map(|_| (ends.0 + shift, ends.1 + shift)).collect();
        }
        let lengths: Vec<f32> = sides.map(|side| side[0].distance(side[1])).collect();
        let whole: f32 = lengths.iter().sum();
        let copies = whole / tile;
        let is_closed = places.first() == places.last();
        let copies = match self.wrap {
            Some(copies) => copies as f32,
            None if is_closed && copies >= 1.0 => copies.round(),
            None => copies,
        };
        let scale = if is_reversed { -copies } else { copies } / whole;
        let mut way = 0.0;
        let ends = lengths.iter().map(|length| {
            let start = way;
            way += length;
            (start * scale + shift, way * scale + shift)
        });
        ends.collect()
    }

    /// Whether a curve looks round whose sides turn this far, in radians.
    fn is_smooth(&self, turn: f32) -> bool {
        self.smooth.unwrap_or(turn <= SMOOTH_TURN)
    }
}
