// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models that a map places, such as a barrel. A map file only names them. What they
//! look like is in files of their own, so whoever loads the map adds the shape.

use crate::{Brush, Face, Paint, Plane};
use glam::{DVec3, Mat3, Mat4, Vec3, Vec4};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Placed in one map.
pub const MAX_MODELS: usize = 2048;
/// Different ones in one map.
pub const MAX_MODEL_FILES: usize = 256;
/// Bytes in the name of one.
pub const MAX_MODEL_NAME: usize = 128;
/// Bytes in the name of an animation. No model can have one with a longer name.
pub const MAX_ANIMATION_NAME: usize = 255;
/// How much smaller or larger a map can make one.
pub const MIN_SCALE: f32 = 0.01;
pub const MAX_SCALE: f32 = 100.0;
/// What players bump into is at least this thick, in metres, or they could slip
/// through a poster.
const THICKNESS: f64 = 0.01;
/// Corners this close to a plane are on it. Less than a player can come to a surface,
/// and more than numbers are rounded at the edge of the largest map.
const ON_PLANE: f64 = 5e-4;
/// A side that would cut off less than this is left out, as a share of the size of the
/// model, and never more than `MAX_LEFT` metres.
const LEFT: f64 = 0.02;
const MAX_LEFT: f64 = 0.01;

/// A model at a place in a map.
#[derive(Clone, Debug)]
pub struct PlacedModel {
    /// Where it is in the file, if the file has lines.
    pub line: Option<usize>,
    /// The path without folder and ending: `furniture/chair` is
    /// `models/furniture/chair.glb`.
    pub name: String,
    /// Where its origin is.
    pub position: Vec3,
    /// Turns it around its origin.
    pub rotation: Mat3,
    pub scale: f32,
    pub solid: Solid,
    /// How it moves by itself.
    pub plays: Plays,
    /// Index into `Map::movers` if it belongs to an entity.
    pub mover: Option<usize>,
    /// What it looks like. `None` until someone has loaded it, and if its file is
    /// missing or broken.
    pub shape: Option<Arc<ModelShape>>,
    /// The names of the animations that it has. Empty without `shape`.
    pub animations: Arc<[String]>,
    /// What players bump into, where the map puts it. Empty without `shape`, and if
    /// `solid` is `None`. Nothing draws it, and the textures of its faces mean nothing.
    pub brushes: Vec<Brush>,
}

/// The animations that a placed model plays, again and again. Only players see them: what
/// they bump into and the shadow stay as at rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Plays {
    /// All of its file, unless two of them change the same thing. Then it stands still.
    #[default]
    All,
    /// It stands still.
    Nothing,
    /// The one with this name.
    Named(String),
}

impl Plays {
    /// What maps call `Nothing`.
    pub const NOTHING: &str = "none";
}

/// What players bump into at a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Solid {
    /// A close convex shape around it.
    #[default]
    Hull,
    /// The box around it, turned with it.
    Box,
    /// Players walk through.
    None,
}

impl Solid {
    pub const ALL: [Self; 3] = [Self::Hull, Self::Box, Self::None];

    /// As maps call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Hull => "hull",
            Self::Box => "box",
            Self::None => "none",
        }
    }
}

/// The surface of a model, around its own origin and in its own size.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelShape {
    /// The smallest box around all of it.
    pub min: Vec3,
    pub max: Vec3,
    /// Counter-clockwise seen from the front. Without the parts that light gets
    /// through, so the box can be larger.
    pub opaque: Vec<[Vec3; 3]>,
}

impl ModelShape {
    /// Those of the box around it.
    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            let side = |axis: usize| if i >> axis & 1 == 1 { self.max } else { self.min }[axis];
            Vec3::from([0, 1, 2].map(side))
        })
    }
}

impl PlacedModel {
    /// The file that it shows.
    pub fn file(&self) -> String {
        format!("models/{}.glb", self.name)
    }

    /// From the model's own space to where the map puts it.
    pub fn transform(&self) -> Mat4 {
        Mat4::from_translation(self.position) * Mat4::from_mat3(self.rotation * self.scale)
    }

    /// The smallest upright box around it. Only its origin while its shape is unknown.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let Some(shape) = &self.shape else {
            return (self.position, self.position);
        };
        // The box around the turned box: each column adds its extent.
        let turned = self.rotation * self.scale;
        let middle = self.position + turned * ((shape.min + shape.max) / 2.0);
        let half = (shape.max - shape.min) / 2.0;
        let half = turned.x_axis.abs() * half.x
            + turned.y_axis.abs() * half.y
            + turned.z_axis.abs() * half.z;
        (middle - half, middle + half)
    }

    /// The box around it, turned with it. `None` while its shape is unknown.
    pub fn around(&self) -> Option<Brush> {
        let shape = self.shape.as_ref()?;
        Reach::of(shape.corners())?.place(&Self {
            solid: Solid::Box,
            shape: None,
            brushes: Vec::new(),
            ..self.clone()
        })
    }

    /// A convex shape for whoever shows only its outline: what players bump into, or
    /// else the box around it.
    pub fn outline(&self) -> Option<Cow<'_, Brush>> {
        match self.brushes.first() {
            Some(brush) => Some(Cow::Borrowed(brush)),
            None => self.around().map(Cow::Owned),
        }
    }

    /// Where a straight way from `start` meets what people see of it, not what they bump
    /// into: the share of `way` until there, and where the surface looks. So a way through
    /// the gaps of a chair meets nothing, and glass does not count. Of a model without opaque
    /// parts, it is the box around it.
    pub fn hit(&self, start: Vec3, way: Vec3) -> Option<(f32, Vec3)> {
        let shape = self.shape.as_ref()?;
        // In the model's own space, where nothing has to be turned for each triangle.
        let back = self.rotation.as_dmat3().transpose() * (1.0 / f64::from(self.scale));
        let from = back * (start.as_dvec3() - self.position.as_dvec3());
        let way = back * way.as_dvec3();
        let (min, max) = (shape.min.as_dvec3(), shape.max.as_dvec3());
        let (enter, side) = meet_box((min, max), from, way)?;
        let (share, normal) = if shape.opaque.is_empty() {
            (enter, side)
        } else {
            let hits = shape.opaque.iter();
            let hits = hits.filter_map(|corners| meet_triangle(corners, from, way));
            hits.min_by(|a, b| a.0.total_cmp(&b.0))?
        };
        let normal = self.rotation * normal.as_vec3();
        (0.0..=1.0)
            .contains(&share)
            .then_some((share as f32, normal))
    }
}

/// Where the endless line gets into a box, which can be before its start, and the side
/// there. `None` if it misses the box or leaves it before its start.
fn meet_box((min, max): (DVec3, DVec3), from: DVec3, way: DVec3) -> Option<(f64, DVec3)> {
    let (mut enter, mut leave, mut side) = (f64::MIN, f64::MAX, DVec3::ZERO);
    for axis in 0..3 {
        // Something flat has no inside, and rounding must not miss it.
        let more = 1e-6 * (1.0 + min[axis].abs().max(max[axis].abs()));
        let (low, high) = (min[axis] - more, max[axis] + more);
        if way[axis] == 0.0 {
            if from[axis] < low || from[axis] > high {
                return None;
            }
            continue;
        }
        let (a, b) = (
            (low - from[axis]) / way[axis],
            (high - from[axis]) / way[axis],
        );
        if a.min(b) > enter {
            enter = a.min(b);
            side = -DVec3::AXES[axis] * way[axis].signum();
        }
        leave = leave.min(a.max(b));
    }
    (enter <= leave && leave >= 0.0 && enter.is_finite()).then_some((enter, side))
}

/// Where a way meets a triangle from either side, and the normal towards its start.
fn meet_triangle(corners: &[Vec3; 3], from: DVec3, way: DVec3) -> Option<(f64, DVec3)> {
    let [a, b, c] = corners.map(|corner| corner.as_dvec3());
    let (ab, ac) = (b - a, c - a);
    let across = way.cross(ac);
    let volume = ab.dot(across);
    if volume == 0.0 {
        return None;
    }
    // Between two triangles there must be no gap.
    const EDGE: f64 = 1e-9;
    let off = from - a;
    let u = off.dot(across) / volume;
    let turned = off.cross(ab);
    let v = way.dot(turned) / volume;
    let share = ac.dot(turned) / volume;
    if u < -EDGE || v < -EDGE || u + v > 1.0 + EDGE || share.is_nan() || share < 0.0 {
        return None;
    }
    let normal = ab.cross(ac).try_normalize()?;
    Some((share, normal * -normal.dot(way).signum()))
}

/// Half of the directions with the components -1, 0 and 1, first the axes. The others
/// are opposite to these.
const DIRECTIONS: [[i8; 3]; 13] = [
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
    [1, 1, 0],
    [1, -1, 0],
    [1, 0, 1],
    [1, 0, -1],
    [0, 1, 1],
    [0, 1, -1],
    [1, 1, 1],
    [1, 1, -1],
    [1, -1, 1],
    [1, -1, -1],
];

/// How far a model reaches in 26 directions, which give a convex shape around it. Made
/// once for each file, and then cheap to put anywhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    /// The least and the most along each of `DIRECTIONS`, which are not 1 long.
    ranges: [(f64, f64); 13],
}

impl Reach {
    /// `None` without points.
    pub fn of(points: impl IntoIterator<Item = Vec3>) -> Option<Self> {
        let mut ranges = [(f64::MAX, f64::MIN); 13];
        for point in points {
            let point = point.as_dvec3();
            for (range, direction) in ranges.iter_mut().zip(DIRECTIONS) {
                let along = point.dot(direction.map(f64::from).into());
                *range = (range.0.min(along), range.1.max(along));
            }
        }
        let is_known = |(min, max): &(f64, f64)| min <= max && (max - min).is_finite();
        ranges.iter().all(is_known).then_some(Self { ranges })
    }

    /// The least and the most along each direction, for whoever keeps it in a file.
    pub fn ranges(&self) -> &[(f64, f64); 13] {
        &self.ranges
    }

    /// The reach with these `ranges`, which can come from a stranger. `None` unless it
    /// could be that of a model with `shape`, all of which is in it.
    pub fn from_ranges(ranges: [(f64, f64); 13], shape: &ModelShape) -> Option<Self> {
        let is_in = |(min, max): (f64, f64), (from, to): (f64, f64)| from <= min && max <= to;
        let (min, max) = (shape.min.as_dvec3(), shape.max.as_dvec3());
        let fits = ranges.iter().zip(DIRECTIONS).enumerate();
        let mut fits = fits.map(|(i, (&range, direction))| match i {
            0..3 => range == (min[i], max[i]) && min[i] <= max[i],
            // Nothing in a box reaches further than its corners.
            _ => {
                let direction = DVec3::from(direction.map(f64::from));
                let middle = direction.dot(min + max) / 2.0;
                let half = direction.abs().dot(max - min) / 2.0;
                let rounding = 1e-9 * (middle.abs() + half);
                let most = (middle - half - rounding, middle + half + rounding);
                range.0 <= range.1 && is_in(range, most)
            }
        });
        if !min.is_finite() || !max.is_finite() || !fits.all(|fits| fits) {
            return None;
        }
        let corners = shape.opaque.as_flattened();
        if !corners.is_empty() {
            let inner = Self::of(corners.iter().copied())?;
            let mut pairs = inner.ranges.into_iter().zip(ranges);
            if !pairs.all(|(inner, range)| is_in(inner, range)) {
                return None;
            }
        }
        Some(Self { ranges })
    }

    /// What players bump into at this model. The box around it if a closer shape
    /// is impossible. `None` if it is not solid, or reaches out of the largest map.
    pub fn place(&self, model: &PlacedModel) -> Option<Brush> {
        let hull = || Carved::around(self.sides(model.scale, 13)).place(model);
        let around = || Carved::around(self.sides(model.scale, 3)).place(model);
        match model.solid {
            Solid::Hull => hull().or_else(around),
            Solid::Box => around(),
            Solid::None => None,
        }
    }

    /// The planes along the first `count` directions, in pairs, at this scale. No two
    /// opposite ones are too close.
    fn sides(&self, scale: f32, count: usize) -> Vec<(DVec3, f64)> {
        let scale = f64::from(scale);
        let ranges = self.ranges.map(|(min, max)| (min * scale, max * scale));
        let ranges = ranges.into_iter().zip(DIRECTIONS).take(count);
        let ranges: Vec<_> = ranges
            .map(|(range, direction)| (range, DVec3::from(direction.map(f64::from))))
            .collect();
        let mut grow = DVec3::ZERO;
        for ((min, max), axis) in &ranges[..3] {
            grow += *axis * ((THICKNESS - (max - min)) / 2.0).max(0.0);
        }
        // Something flat can also lie across the axes.
        let is_thin = |((min, max), direction): &((f64, f64), DVec3)| {
            max - min + 2.0 * grow.dot(direction.abs()) < THICKNESS * direction.length()
        };
        if ranges[3..].iter().any(is_thin) {
            grow += THICKNESS / 2.0;
        }
        let sides = ranges.iter().flat_map(|((min, max), direction)| {
            let (length, more) = (direction.length(), grow.dot(direction.abs()));
            let normal = direction / length;
            [
                (normal, (max + more) / length),
                (-normal, (more - min) / length),
            ]
        });
        sides.collect()
    }
}

/// A convex shape while planes cut it, one after the other. Faces name their corners by
/// index, so it stays closed however corners are rounded.
struct Carved {
    corners: Vec<DVec3>,
    faces: Vec<Side>,
}

struct Side {
    normal: DVec3,
    distance: f64,
    /// Counter-clockwise, seen from outside.
    corners: Vec<usize>,
}

impl Carved {
    /// The space behind these planes. The first six are a box, as `Reach::sides` gives
    /// them.
    fn around(sides: Vec<(DVec3, f64)>) -> Self {
        let far = |axis: usize, side: usize| {
            let (normal, distance) = sides[2 * axis + side];
            normal[axis] * distance
        };
        // Each bit says on which side of an axis the corner is.
        let corner = |i: usize| DVec3::from([0, 1, 2].map(|axis| far(axis, 1 - (i >> axis & 1))));
        let corners: Vec<DVec3> = (0..8).map(corner).collect();
        let outlines = [
            [1, 3, 7, 5],
            [0, 4, 6, 2],
            [2, 6, 7, 3],
            [0, 1, 5, 4],
            [4, 5, 7, 6],
            [0, 2, 3, 1],
        ];
        let faces = sides.iter().zip(outlines);
        let faces = faces.map(|(&(normal, distance), corners)| Side {
            normal,
            distance,
            corners: corners.into(),
        });
        let size = corners[0].distance(corners[7]);
        let least = (LEFT * size).clamp(2.0 * ON_PLANE, MAX_LEFT);
        let mut shape = Self {
            faces: faces.collect(),
            corners,
        };
        for &(normal, distance) in &sides[6..] {
            shape.cut(normal, distance, least);
        }
        shape
    }

    /// Takes away what is in front of a plane, unless that is less than `least` metres.
    fn cut(&mut self, normal: DVec3, distance: f64, least: f64) {
        let height = |corner: &DVec3| normal.dot(*corner) - distance;
        let heights: Vec<f64> = self.corners.iter().map(height).collect();
        let used = || self.faces.iter().flat_map(|face| &face.corners);
        let is_worth_it = used().any(|&i| heights[i] > least);
        if !is_worth_it || !used().any(|&i| heights[i] < -ON_PLANE) {
            return;
        }
        // The new corner on each edge, and what comes after each corner of the new face.
        let mut made: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut next: BTreeMap<usize, usize> = BTreeMap::new();
        for face in &mut self.faces {
            // Each corner that stays, and whether something is gone right after it.
            let mut left: Vec<(usize, bool)> = Vec::new();
            let mut starts_gone = false;
            let ends = face.corners.iter().cycle().skip(1);
            for (&a, &b) in face.corners.iter().zip(ends) {
                let (up, down) = (heights[a], heights[b]);
                if up <= ON_PLANE {
                    left.push((a, false));
                } else if let Some((_, is_gone)) = left.last_mut() {
                    *is_gone = true;
                } else {
                    starts_gone = true;
                }
                if up.min(down) < -ON_PLANE && up.max(down) > ON_PLANE {
                    let corners = &mut self.corners;
                    let corner = *made.entry((a.min(b), a.max(b))).or_insert_with(|| {
                        corners.push(corners[a].lerp(corners[b], up / (up - down)));
                        corners.len() - 1
                    });
                    left.push((corner, false));
                }
            }
            if let Some((_, is_gone)) = left.last_mut() {
                *is_gone |= starts_gone;
            }
            // There the face now ends at the new one, which has the same edge in the
            // other direction.
            for (i, &(from, is_gone)) in left.iter().enumerate() {
                let (to, _) = left[(i + 1) % left.len()];
                if is_gone && from != to {
                    next.insert(to, from);
                }
            }
            face.corners = left.into_iter().map(|(corner, _)| corner).collect();
        }
        self.faces.retain(|face| face.corners.len() > 2);
        let Some(&first) = next.keys().next() else {
            return;
        };
        let mut corners = vec![first];
        while let Some(&after) = next.get(&corners[corners.len() - 1]) {
            if after == first || corners.len() > next.len() {
                break;
            }
            corners.push(after);
        }
        self.faces.push(Side {
            normal,
            distance,
            corners,
        });
    }

    /// `None` if it would be too thin or too far from the middle of the map, or if
    /// rounding has torn it.
    fn place(&self, model: &PlacedModel) -> Option<Brush> {
        let (rotation, position) = (model.rotation.as_dmat3(), model.position.as_dvec3());
        // Nobody sees it.
        let paint = Paint {
            texture: 0,
            u: Vec4::ZERO,
            v: Vec4::ZERO,
        };
        let faces = self.faces.iter().map(|face| {
            let normal = rotation * face.normal;
            let corners = face.corners.iter();
            Face {
                plane: Plane {
                    normal: normal.as_vec3(),
                    distance: (normal.dot(position) + face.distance) as f32,
                },
                paint,
                side: None,
                corners: corners
                    .map(|&i| (position + rotation * self.corners[i]).as_vec3())
                    .collect(),
                normals: Vec::new(),
            }
        });
        let mut brush = Brush::enclosed_by(faces.collect()).ok()?;
        brush.line = model.line;
        Some(brush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(solid: Solid, scale: f32) -> PlacedModel {
        PlacedModel {
            line: Some(7),
            name: "a".into(),
            position: Vec3::ZERO,
            rotation: Mat3::IDENTITY,
            scale,
            solid,
            plays: Plays::All,
            mover: None,
            shape: None,
            animations: Default::default(),
            brushes: Vec::new(),
        }
    }

    fn corners(min: Vec3, max: Vec3) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            Vec3::from([0, 1, 2].map(|axis| match i >> axis & 1 {
                0 => min[axis],
                _ => max[axis],
            }))
        })
    }

    /// How far the furthest of these points is outside.
    fn outside(brush: &Brush, model: &PlacedModel, points: &[Vec3]) -> f32 {
        let place = model.transform();
        let planes = brush.faces().iter().map(|face| face.plane);
        let heights = planes.flat_map(|plane| {
            let points = points.iter().map(|p| place.transform_point3(*p));
            points.map(move |p| plane.normal.dot(p) - plane.distance)
        });
        heights.fold(f32::MIN, f32::max)
    }

    /// Numbers from 0 to 1 that look random, and are the same in every run.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 40) as f32 / (1 << 24) as f32
        }

        fn point(&mut self) -> Vec3 {
            Vec3::from([0; 3].map(|_| 2.0 * self.next() - 1.0))
        }
    }

    #[test]
    fn a_model_that_is_a_box_gives_exactly_that_box() {
        let (min, max) = (Vec3::new(-0.3, -0.5, 0.0), Vec3::new(0.3, 0.7, 1.1));
        let reach = Reach::of(corners(min, max)).unwrap();
        for solid in [Solid::Hull, Solid::Box] {
            let brush = reach.place(&placed(solid, 1.0)).unwrap();
            assert_eq!((brush.faces().len(), brush.bounds()), (6, (min, max)));
            assert_eq!(brush.line, Some(7));
            let twice = reach.place(&placed(solid, 2.0)).unwrap();
            assert_eq!(twice.bounds(), (min * 2.0, max * 2.0));
        }
        assert!(reach.place(&placed(Solid::None, 1.0)).is_none());
        assert_eq!(Reach::of([]), None);
    }

    #[test]
    fn a_barrel_has_no_corners_to_bump_into() {
        let ring = [
            [1.0, 0.0],
            [0.7, 0.7],
            [0.0, 1.0],
            [-0.7, 0.7],
            [-1.0, 0.0],
            [-0.7, -0.7],
            [0.0, -1.0],
            [0.7, -0.7],
        ];
        let points = ring.map(|[x, y]| [Vec3::new(x, y, 0.0), Vec3::new(x, y, 2.0)]);
        let reach = Reach::of(points.into_iter().flatten()).unwrap();
        let corner = Vec3::new(0.95, 0.95, 1.0);
        let hull = reach.place(&placed(Solid::Hull, 1.0)).unwrap();
        assert!(!hull.contains(corner) && hull.contains(Vec3::new(0.65, 0.65, 1.0)));
        let around = reach.place(&placed(Solid::Box, 1.0)).unwrap();
        assert!(around.contains(corner));
    }

    #[test]
    fn a_pyramid_of_any_size_is_narrow_at_its_top() {
        let base = corners(Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.0));
        let reach = Reach::of(base.into_iter().chain([Vec3::Z])).unwrap();
        for scale in [0.05, 1.0, 30.0] {
            let hull = reach.place(&placed(Solid::Hull, scale)).unwrap();
            let at = |x, z| hull.contains(Vec3::new(x, 0.0, z) * scale);
            assert!(at(0.0, 0.9) && at(0.8, 0.1) && !at(0.5, 0.6), "{scale}");
        }
    }

    #[test]
    fn flat_and_tiny_models_are_thick_enough_to_bump_into() {
        let sheet = [Vec3::ZERO, Vec3::X, Vec3::X + Vec3::Z, Vec3::Z];
        let across = [Vec3::ZERO, Vec3::X + Vec3::Y, Vec3::Z];
        let line = [Vec3::ZERO, Vec3::new(1.0, 0.4, 0.2)];
        for points in [&sheet[..], &across, &line, &[Vec3::ONE]] {
            let reach = Reach::of(points.iter().copied()).unwrap();
            for scale in [MIN_SCALE, 1.0, 50.0] {
                for solid in [Solid::Hull, Solid::Box] {
                    let model = placed(solid, scale);
                    let brush = reach.place(&model).unwrap();
                    assert!(outside(&brush, &model, points) < 1e-4);
                    let (min, max) = brush.bounds();
                    assert!((max - min).min_element() > 0.99 * THICKNESS as f32);
                    let most = scale + THICKNESS as f32 * 1.01;
                    assert!((max - min).max_element() <= most, "{:?}", max - min);
                }
            }
        }
    }

    #[test]
    fn a_model_beyond_the_map_has_no_shape() {
        let reach = Reach::of(corners(Vec3::ZERO, Vec3::ONE)).unwrap();
        let mut model = placed(Solid::Hull, 1.0);
        model.position.x = 999.5;
        assert!(reach.place(&model).is_none());
        model.position.x = f32::NAN;
        assert!(reach.place(&model).is_none());
        assert_eq!(Reach::of([Vec3::NAN]), None);
        assert_eq!(Reach::of([Vec3::INFINITY]), None);
    }

    /// Two walls along Y, 1 m high and 2 m apart, with nothing between them.
    fn gate() -> Arc<ModelShape> {
        let wall = |x: f32| {
            let [a, b] = [Vec3::new(x, -1.0, 0.0), Vec3::new(x, 1.0, 0.0)];
            [[a, b, b + Vec3::Z], [a, b + Vec3::Z, a + Vec3::Z]]
        };
        Arc::new(ModelShape {
            min: Vec3::new(-1.0, -1.0, 0.0),
            max: Vec3::new(1.0, 1.0, 1.0),
            opaque: [-1.0, 1.0].into_iter().flat_map(wall).collect(),
        })
    }

    #[test]
    fn a_way_meets_what_people_see_and_goes_through_gaps() {
        for solid in Solid::ALL {
            let mut model = PlacedModel {
                shape: Some(gate()),
                ..placed(solid, 1.0)
            };
            let hit = |model: &PlacedModel, from: [f32; 3], way: [f32; 3]| {
                model.hit(from.into(), way.into())
            };
            let near = |found: Option<(f32, Vec3)>, share: f32, normal: Vec3| {
                let (at, side) = found.unwrap();
                assert!((at - share).abs() < 1e-5, "{at}");
                assert!(side.distance(normal) < 1e-5, "{side}");
            };
            near(
                hit(&model, [-3.0, 0.0, 0.5], [8.0, 0.0, 0.0]),
                0.25,
                -Vec3::X,
            );
            // From between them, one of them is behind.
            near(hit(&model, [0.0, 0.0, 0.5], [2.0, 0.0, 0.0]), 0.5, -Vec3::X);
            assert_eq!(hit(&model, [0.0, -3.0, 0.5], [0.0, 8.0, 0.0]), None);
            assert_eq!(hit(&model, [0.0, 0.0, 3.0], [0.0, 0.0, -8.0]), None);
            assert_eq!(
                hit(&model, [-3.0, 0.0, 0.5], [1.0, 0.0, 0.0]),
                None,
                "too short"
            );
            assert_eq!(hit(&model, [-3.0, 0.0, 1.1], [8.0, 0.0, 0.0]), None);
            // Turned to the left by 90 degrees, twice as large and elsewhere.
            model.rotation = Mat3::from_cols(Vec3::Y, -Vec3::X, Vec3::Z);
            (model.scale, model.position) = (2.0, Vec3::new(10.0, 0.0, 0.0));
            near(
                hit(&model, [10.0, -6.0, 1.9], [0.0, 8.0, 0.0]),
                0.5,
                -Vec3::Y,
            );
            assert_eq!(hit(&model, [5.0, 0.0, 1.0], [10.0, 0.0, 0.0]), None);
            // Glass can be hit anywhere.
            let mut glass = ModelShape::clone(&gate());
            glass.opaque.clear();
            model.shape = Some(Arc::new(glass));
            near(
                hit(&model, [5.0, 0.0, 1.0], [10.0, 0.0, 0.0]),
                0.3,
                -Vec3::X,
            );
            model.shape = None;
            assert_eq!(hit(&model, [5.0, 0.0, 1.0], [10.0, 0.0, 0.0]), None);
            assert!(model.outline().is_none());
        }
    }

    #[test]
    fn the_box_around_a_model_turns_with_it() {
        let turn = std::f32::consts::FRAC_PI_4;
        let model = PlacedModel {
            shape: Some(gate()),
            rotation: Mat3::from_rotation_z(turn),
            position: Vec3::new(5.0, 0.0, 0.0),
            ..placed(Solid::None, 1.0)
        };
        let around = model.around().unwrap();
        assert_eq!(around.faces().len(), 6);
        let (min, max) = around.bounds();
        let half = 2f32.sqrt();
        assert!(min.distance(Vec3::new(5.0 - half, -half, 0.0)) < 1e-5);
        assert!(max.distance(Vec3::new(5.0 + half, half, 1.0)) < 1e-5);
    }

    /// How many clouds of points the next test tries. More with `CLOUDS`.
    fn clouds() -> u64 {
        let wanted = std::env::var("CLOUDS").ok();
        wanted.and_then(|count| count.parse().ok()).unwrap_or(3000)
    }

    #[test]
    fn any_points_are_inside_a_close_shape() {
        let mut boxes = 0;
        for seed in 0..clouds() {
            let mut random = Random(seed);
            let stretch = Vec3::from([0; 3].map(|_| match (random.next() * 4.0) as u32 {
                0 => 1e-4,
                1 => 0.01,
                2 => 0.3,
                _ => 1.0,
            }));
            let count = 1 + (random.next() * 40.0) as usize;
            // Some lie on a grid, so that many corners meet.
            let grid = [0.0, 2.0, 4.0][(random.next() * 3.0) as usize];
            let points: Vec<Vec3> = (0..count)
                .map(|_| match (random.point(), grid) {
                    (point, 0.0) => point * stretch,
                    (point, grid) => (point * grid).round() / grid * stretch,
                })
                .collect();
            let [x, y] = [0; 2].map(|_| random.point().try_normalize().unwrap_or(Vec3::X));
            let z = x.cross(y).try_normalize().unwrap_or(Vec3::Z);
            let model = PlacedModel {
                position: random.point() * [0.0, 10.0, 900.0][(random.next() * 3.0) as usize],
                rotation: match random.next() < 0.3 {
                    true => Mat3::IDENTITY,
                    false => Mat3::from_cols(x, z.cross(x), z),
                },
                ..placed(Solid::Hull, 10f32.powf(4.0 * random.next() - 2.0).min(40.0))
            };
            let rotated = model.rotation.determinant();
            if (rotated - 1.0).abs() > 1e-3 {
                continue;
            }
            let reach = Reach::of(points.iter().copied()).unwrap();
            let sides = |count| Carved::around(reach.sides(model.scale, count));
            boxes += u32::from(sides(13).place(&model).is_none());
            let brush = reach.place(&model).unwrap_or_else(|| panic!("seed {seed}"));
            let off = outside(&brush, &model, &points);
            assert!(off < 5e-4, "{off} in seed {seed}");
            // The corners are where the planes say.
            for face in brush.faces() {
                for corner in brush.faces().iter().flat_map(Face::corners) {
                    let height = face.plane.normal.dot(*corner) - face.plane.distance;
                    assert!(height < 2e-3, "{height} in seed {seed}");
                }
            }
        }
        assert_eq!(boxes, 0, "shapes that became boxes");
    }
}
