// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Convex shapes: their corners, faces and edges, and how heavy they are.

use glam::{Mat3, Quat, Vec3};
use map_api::Brush;
use rigid_api::{Place, Solid};

/// A shape around more points than this is made around the outermost ones only, because
/// the time that two shapes take grows with the product of their edges.
const MAX_POINTS: usize = 32;
/// More faces than any shape can have: one with 32 corners has at most 60.
pub const MAX_FACES: usize = 64;
/// Corners that are closer together than this are the same, in metres.
const SAME: f32 = 1e-4;
/// The same for given points, as a share of the size of the shape.
const CLOSE: f32 = 0.005;
/// Points that are farther out than others by less than this change nothing.
const FLAT: f32 = 1e-4;
/// Sides are one if the cosine between them is more than this.
const SAME_WAY: f32 = 0.9999;

#[derive(Clone)]
pub struct Hull {
    pub points: Vec<Vec3>,
    /// Of each face, out of the shape.
    pub normals: Vec<Vec3>,
    pub distances: Vec<f32>,
    /// Where the corners of each face begin and end in `order`.
    loops: Vec<(u16, u16)>,
    /// Corners of all faces, counter-clockwise seen from outside.
    order: Vec<u16>,
    pub edges: Vec<Edge>,
    pub center: Vec3,
    pub min: Vec3,
    pub max: Vec3,
}

/// Seen from outside of the left face, it goes counter-clockwise around it.
#[derive(Clone, Copy)]
pub struct Edge {
    pub ends: [u16; 2],
    pub left: u16,
    pub right: u16,
}

/// What a shape weighs if 1 cubic metre of it weighs 1.
#[derive(Clone, Copy)]
pub struct Weight {
    pub volume: f32,
    pub center: Vec3,
    /// The sum of `p * p^T` over the shape, seen from its center.
    pub spread: Mat3,
}

impl Hull {
    pub fn of_brush(brush: &Brush) -> Option<Self> {
        let faces = brush.faces().iter();
        Self::new(faces.map(|face| (face.plane.normal, face.corners().to_vec())))
    }

    pub fn of_solid(solid: &Solid) -> Option<Self> {
        match solid {
            Solid::Box { half, place } => Self::of_box(*half, *place),
            Solid::Hull(points) => Self::around(points),
        }
    }

    fn of_box(half: Vec3, place: Place) -> Option<Self> {
        let sides = (0..6).map(|side| {
            let axis = |i: usize| Vec3::AXES[(side / 2 + i) % 3];
            let sign = if side % 2 == 0 { 1.0 } else { -1.0 };
            let normal = axis(0) * sign;
            let (u, v) = (axis(1) * sign, axis(2));
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            let corners = corners.map(|(a, b)| place.apply((normal + u * a + v * b) * half));
            (place.turn * normal, corners.to_vec())
        });
        Self::new(sides)
    }

    /// The smallest one around these points. `None` if they are all on one plane.
    fn around(points: &[Vec3]) -> Option<Self> {
        let points = outermost(points);
        let triangles = triangles(&points)?;
        let sides = sides(&triangles, &points);
        Self::new(sides.into_iter().map(|(normal, corners)| {
            let corners = corners.into_iter().map(|i| points[i]);
            (normal, corners.collect())
        }))
    }

    /// From the normal and the corners of each face.
    fn new(faces: impl Iterator<Item = (Vec3, Vec<Vec3>)>) -> Option<Self> {
        let mut hull = Self {
            points: Vec::new(),
            normals: Vec::new(),
            distances: Vec::new(),
            loops: Vec::new(),
            order: Vec::new(),
            edges: Vec::new(),
            center: Vec3::ZERO,
            min: Vec3::ZERO,
            max: Vec3::ZERO,
        };
        for (normal, corners) in faces {
            let start = hull.order.len();
            for corner in corners {
                let known = hull.points.iter().position(|p| p.distance(corner) < SAME);
                let index = known.unwrap_or_else(|| {
                    hull.points.push(corner);
                    hull.points.len() - 1
                }) as u16;
                if !hull.order[start..].contains(&index) {
                    hull.order.push(index);
                }
            }
            if hull.order.len() < start + 3 {
                hull.order.truncate(start);
                continue;
            }
            hull.loops.push((start as u16, hull.order.len() as u16));
            hull.normals.push(normal);
        }
        if hull.normals.len() > MAX_FACES || hull.normals.len() < 4 {
            return None;
        }
        let side = |face: usize| {
            let corners = hull.corners(face);
            (0..corners.len()).map(move |i| (corners[i], corners[(i + 1) % corners.len()]))
        };
        let sides: Vec<_> = (0..hull.normals.len())
            .flat_map(|face| side(face).map(move |ends| (face, ends)))
            .collect();
        let mut edges = Vec::new();
        for &(left, (a, b)) in &sides {
            let other = sides.iter().find(|(_, ends)| *ends == (b, a));
            let Some(&(right, _)) = other.filter(|_| a < b) else {
                continue;
            };
            // Between two halves of one flat side is no edge.
            if hull.normals[left].dot(hull.normals[right]) < SAME_WAY {
                edges.push(Edge {
                    ends: [a, b],
                    left: left as u16,
                    right: right as u16,
                });
            }
        }
        hull.edges = edges;
        hull.distances = vec![0.0; hull.normals.len()];
        hull.measure();
        (hull.weight().volume > 1e-9).then_some(hull)
    }

    /// Fills in what follows from the corners and normals.
    fn measure(&mut self) {
        self.min = self.points.iter().copied().fold(Vec3::MAX, Vec3::min);
        self.max = self.points.iter().copied().fold(Vec3::MIN, Vec3::max);
        self.center = self.points.iter().sum::<Vec3>() / self.points.len() as f32;
        for (distance, normal) in self.distances.iter_mut().zip(&self.normals) {
            let heights = self.points.iter().map(|p| normal.dot(*p));
            *distance = heights.fold(f32::NEG_INFINITY, f32::max);
        }
    }

    /// The corners of a face, as positions in `points`.
    pub fn corners(&self, face: usize) -> &[u16] {
        let (start, end) = self.loops[face];
        &self.order[usize::from(start)..usize::from(end)]
    }

    pub fn point(&self, index: u16) -> Vec3 {
        self.points[usize::from(index)]
    }

    /// Becomes what `home` is at another place.
    pub fn follow(&mut self, home: &Self, turn: Quat, position: Vec3) {
        let matrix = Mat3::from_quat(turn);
        for (point, home) in self.points.iter_mut().zip(&home.points) {
            *point = matrix * *home + position;
        }
        for (normal, home) in self.normals.iter_mut().zip(&home.normals) {
            *normal = matrix * *home;
        }
        for ((distance, home), normal) in self
            .distances
            .iter_mut()
            .zip(&home.distances)
            .zip(&self.normals)
        {
            *distance = home + normal.dot(position);
        }
        self.center = matrix * home.center + position;
        self.min = self.points.iter().copied().fold(Vec3::MAX, Vec3::min);
        self.max = self.points.iter().copied().fold(Vec3::MIN, Vec3::max);
    }

    pub fn moved(mut self, by: Vec3) -> Self {
        for point in &mut self.points {
            *point += by;
        }
        self.measure();
        self
    }

    /// Cut into pyramids from its middle to triangles of its faces.
    pub fn weight(&self) -> Weight {
        let origin = self.center;
        let (mut six, mut first, mut second) = (0.0, Vec3::ZERO, Mat3::ZERO);
        for face in 0..self.normals.len() {
            let corners = self.corners(face);
            let a = self.point(corners[0]) - origin;
            for pair in corners[1..].windows(2) {
                let [b, c] = [pair[0], pair[1]].map(|i| self.point(i) - origin);
                let size = a.dot(b.cross(c));
                let sum = a + b + c;
                six += size;
                first += sum * size;
                second += (outer(a) + outer(b) + outer(c) + outer(sum)) * size;
            }
        }
        let volume = six / 6.0;
        let center = first / 24.0 / volume.max(1e-12);
        Weight {
            volume,
            center: origin + center,
            spread: second * (1.0 / 120.0) - outer(center) * volume,
        }
    }

    /// How far a point is outside. Less than 0 is inside.
    pub fn distance(&self, point: Vec3) -> f32 {
        let planes = self.normals.iter().zip(&self.distances);
        let heights = planes.map(|(normal, distance)| normal.dot(point) - distance);
        heights.fold(f32::NEG_INFINITY, f32::max)
    }

    /// The face where a line enters if it starts outside, and how much of it is inside.
    pub fn cut(&self, from: Vec3, to: Vec3) -> (Option<usize>, f32) {
        let (mut enter, mut leave, mut face) = (0.0f32, 1.0f32, None);
        for (i, (normal, distance)) in self.normals.iter().zip(&self.distances).enumerate() {
            let (a, b) = (normal.dot(from) - distance, normal.dot(to) - distance);
            if a > 0.0 && b > 0.0 {
                return (None, 0.0);
            }
            if a > 0.0 && a / (a - b) >= enter {
                (enter, face) = (a / (a - b), Some(i));
            } else if b > 0.0 {
                leave = leave.min(a / (a - b));
            }
        }
        match leave > enter {
            true => (face, (leave - enter) * from.distance(to)),
            false => (None, 0.0),
        }
    }
}

pub fn outer(v: Vec3) -> Mat3 {
    Mat3::from_cols(v * v.x, v * v.y, v * v.z)
}

/// What resists turning, for a mass that is spread like this.
pub fn inertia(spread: Mat3) -> Mat3 {
    let trace = spread.x_axis.x + spread.y_axis.y + spread.z_axis.z;
    Mat3::from_diagonal(Vec3::splat(trace)) - spread
}

/// At most `MAX_POINTS`. Of points that are very close together it takes one, because
/// rounding would decide which sides they have.
fn outermost(points: &[Vec3]) -> Vec<Vec3> {
    let min = points.iter().copied().fold(Vec3::MAX, Vec3::min);
    let max = points.iter().copied().fold(Vec3::MIN, Vec3::max);
    let close = (min.distance(max) * CLOSE).max(SAME);
    let mut kept: Vec<Vec3> = Vec::new();
    let mut keep = |point: Vec3| {
        let is_new = !kept.iter().any(|p| p.distance(point) < close);
        if is_new && kept.len() < MAX_POINTS {
            kept.push(point);
        }
        is_new
    };
    if points.len() <= 4 * MAX_POINTS && points.iter().filter(|p| keep(**p)).count() <= MAX_POINTS {
        return kept;
    }
    kept.clear();
    let steps = [0i32, -1, 1, -2, 2];
    let all = steps.iter().flat_map(|x| {
        let yz = steps.iter().flat_map(|y| steps.iter().map(move |z| (y, z)));
        yz.map(move |(y, z)| [*x, *y, *z])
    });
    let mut directions: Vec<[i32; 3]> = all.filter(|d| *d != [0; 3]).collect();
    directions.sort_by_key(|d| d.iter().map(|n| n * n).sum::<i32>());
    for direction in directions {
        let direction = Vec3::from(direction.map(|n| n as f32));
        let farthest = points
            .iter()
            .max_by(|a, b| direction.dot(**a).total_cmp(&direction.dot(**b)));
        if let Some(farthest) = farthest
            && kept.len() < MAX_POINTS
            && !kept.iter().any(|p| p.distance(*farthest) < close)
        {
            kept.push(*farthest);
        }
    }
    kept
}

/// Corners of a triangle, counter-clockwise seen from outside.
type Triangle = [usize; 3];

fn normal_of([a, b, c]: Triangle, points: &[Vec3]) -> Vec3 {
    let [a, b, c] = [a, b, c].map(|i| points[i]);
    (b - a).cross(c - a).normalize_or_zero()
}

/// Goes around a triangle.
fn around([a, b, c]: Triangle) -> [(usize, usize); 3] {
    [(a, b), (b, c), (c, a)]
}

/// A closed surface of triangles around points, of which no two are close together.
///
/// It starts with a pyramid. Each point outside of it takes away the triangles that it
/// sees, and new ones from the edge of the hole to the point close it again.
fn triangles(points: &[Vec3]) -> Option<Vec<Triangle>> {
    let farthest = |value: &dyn Fn(Vec3) -> f32| {
        let all = points.iter().enumerate().map(|(i, p)| (i, value(*p)));
        all.max_by(|a, b| a.1.total_cmp(&b.1))
    };
    let a = 0;
    let first = *points.first()?;
    let (b, _) = farthest(&|p| p.distance_squared(first))?;
    let way = (points[b] - first).normalize_or_zero();
    let (c, _) = farthest(&|p| way.cross(p - first).length_squared())?;
    let normal = normal_of([a, b, c], points);
    let (d, away) = farthest(&|p| normal.dot(p - first).abs())?;
    if away < 1e-3 {
        return None;
    }
    let is_above = normal.dot(points[d] - first) > 0.0;
    let (b, c) = if is_above { (c, b) } else { (b, c) };
    let mut triangles = vec![[a, b, c], [a, c, d], [c, b, d], [b, a, d]];
    for (new, point) in points.iter().enumerate() {
        if [a, b, c, d].contains(&new) {
            continue;
        }
        let height = |t: &Triangle| normal_of(*t, points).dot(*point - points[t[0]]);
        let heights: Vec<f32> = triangles.iter().map(height).collect();
        let highest = (0..heights.len()).max_by(|a, b| heights[*a].total_cmp(&heights[*b]))?;
        if heights[highest] < FLAT {
            continue;
        }
        // From one to its neighbors, so that rounding never makes two holes.
        let mut hole = vec![highest];
        let mut next = 0;
        while let Some(&at) = hole.get(next) {
            for (a, b) in around(triangles[at]) {
                let neighbor = triangles
                    .iter()
                    .position(|t| around(*t).contains(&(b, a)))?;
                if heights[neighbor] > 0.0 && !hole.contains(&neighbor) {
                    hole.push(neighbor);
                }
            }
            next += 1;
        }
        let sides = |i: &usize| around(triangles[*i]);
        let edge: Vec<_> = hole.iter().flat_map(sides).collect();
        let edge = edge.iter().filter(|(a, b)| !edge.contains(&(*b, *a)));
        let added: Vec<Triangle> = edge.map(|(a, b)| [*a, *b, new]).collect();
        let mut i = 0;
        triangles.retain(|_| {
            i += 1;
            !hole.contains(&(i - 1))
        });
        triangles.extend(added);
    }
    Some(triangles)
}

/// Joins triangles to flat sides, so that things can rest on all corners of a side.
fn sides(triangles: &[Triangle], points: &[Vec3]) -> Vec<(Vec3, Vec<usize>)> {
    let mut is_known = vec![false; triangles.len()];
    let mut sides = Vec::new();
    for first in 0..triangles.len() {
        if is_known[first] {
            continue;
        }
        let normal = normal_of(triangles[first], points);
        let mut outline: Vec<usize> = triangles[first].to_vec();
        is_known[first] = true;
        // Takes one neighbor after the other, whose third corner comes between two.
        let mut i = 0;
        while i < outline.len() {
            let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
            let neighbor = (0..triangles.len()).find(|n| {
                !is_known[*n]
                    && around(triangles[*n]).contains(&(b, a))
                    && normal_of(triangles[*n], points).dot(normal) > SAME_WAY
            });
            let third =
                neighbor.and_then(|n| triangles[n].into_iter().find(|c| *c != a && *c != b));
            match (neighbor, third) {
                (Some(neighbor), Some(third)) if !outline.contains(&third) => {
                    is_known[neighbor] = true;
                    outline.insert(i + 1, third);
                }
                _ => i += 1,
            }
        }
        sides.push((normal, outline));
    }
    sides
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Vec<Vec3> {
        let all = (0..8).map(|i| [i & 1, i >> 1 & 1, i >> 2].map(|n| n as f32));
        all.map(Vec3::from).collect()
    }

    #[test]
    fn a_hull_has_only_outer_corners_and_whole_sides() {
        let mut points = cube();
        points.extend([Vec3::splat(0.5), Vec3::new(0.5, 0.5, 1.0), Vec3::ZERO]);
        points.push(Vec3::new(0.5, 0.0, 0.0));
        let hull = Hull::around(&points).unwrap();
        let counts = (hull.points.len(), hull.normals.len(), hull.edges.len());
        assert_eq!(counts, (8, 6, 12));
        let weight = hull.weight();
        assert!((weight.volume - 1.0).abs() < 1e-5);
        assert!(weight.center.distance(Vec3::splat(0.5)) < 1e-5);
        // A cube of 1 kilogram and 1 metre.
        let turning = inertia(weight.spread);
        assert!(turning.abs_diff_eq(Mat3::from_diagonal(Vec3::splat(1.0 / 6.0)), 1e-5));
    }

    #[test]
    fn flat_things_are_no_hull() {
        let flat: Vec<Vec3> = cube()
            .into_iter()
            .map(|p| p * Vec3::new(1.0, 1.0, 0.0))
            .collect();
        assert!(Hull::around(&flat).is_none());
        assert!(Hull::around(&[Vec3::ONE; 9]).is_none());
        let line: Vec<Vec3> = (0..9).map(|i| Vec3::X * i as f32).collect();
        assert!(Hull::around(&line).is_none());
    }

    #[test]
    fn a_ball_of_many_points_becomes_a_closed_hull_of_few() {
        let mut points = Vec::new();
        for i in 0..40 {
            for j in 0..40 {
                let turn = Quat::from_rotation_z(i as f32 * 0.157)
                    * Quat::from_rotation_y(j as f32 * 0.157);
                points.push(turn * Vec3::X);
            }
        }
        for count in [20, 60, 1600] {
            let some: Vec<Vec3> = points
                .iter()
                .copied()
                .step_by(1600 / (count + 1) + 1)
                .collect();
            let hull = Hull::around(&some).unwrap();
            // Euler's rule holds for everything closed, if no side was split.
            let (corners, sides, edges) = (hull.points.len(), hull.normals.len(), hull.edges.len());
            assert_eq!(corners + sides, edges + 2, "{count}");
        }
        assert!(Hull::around(&points).unwrap().weight().volume > 3.0);
    }

    #[test]
    fn a_line_enters_where_it_comes_from() {
        let hull = Hull::of_box(Vec3::new(0.05, 1.0, 1.0), Place::HOME).unwrap();
        let (face, inside) = hull.cut(Vec3::NEG_X, Vec3::X);
        assert!(hull.normals[face.unwrap()].distance(Vec3::NEG_X) < 1e-6);
        assert!((inside - 0.1).abs() < 1e-6);
        let (face, inside) = hull.cut(Vec3::ZERO, Vec3::X);
        assert!(face.is_none() && (inside - 0.05).abs() < 1e-6);
        let beside = hull.cut(Vec3::NEG_X + Vec3::Y * 3.0, Vec3::X);
        assert_eq!(beside, (None, 0.0));
    }
}
