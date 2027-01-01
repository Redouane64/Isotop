// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where two convex shapes touch, or will soon.
//!
//! Two of them are apart exactly if a plane fits between them, which then lies along a face
//! of one, or along an edge of each. This looks for the plane with the most space around
//! it. If they overlap, it is the shortest way out.

use crate::hull::{Hull, MAX_FACES};
use glam::Vec3;

/// More than this don't hold anything better.
pub const MAX_POINTS: usize = 4;
/// Edges have to be better than faces by this, in metres: a face has more points to rest
/// on, and choosing another one all the time would shake.
const PREFERENCE: f32 = 0.002;

#[derive(Clone, Copy, Default)]
pub struct Point {
    pub at: Vec3,
    /// How far the two are apart here. Less than 0 is how far they overlap.
    pub apart: f32,
    /// The same as long as the same corners and edges touch.
    pub id: u32,
}

#[derive(Clone, Copy)]
pub struct Touch {
    /// From the first shape to the second.
    pub normal: Vec3,
    points: [Point; MAX_POINTS],
    count: usize,
}

impl Touch {
    pub fn points(&self) -> &[Point] {
        &self.points[..self.count]
    }

    pub fn retain(&mut self, keep: impl Fn(&Point) -> bool) {
        let mut count = 0;
        for i in 0..self.count {
            if keep(&self.points[i]) {
                self.points[count] = self.points[i];
                count += 1;
            }
        }
        self.count = count;
    }
}

/// Memory that is used again, so that nothing is allocated for each pair.
#[derive(Default)]
pub struct Scratch {
    polygon: Vec<Point>,
    clipped: Vec<Point>,
}

/// `None` if there is more than `margin` between them.
pub fn touch(a: &Hull, b: &Hull, margin: f32, scratch: &mut Scratch) -> Option<Touch> {
    let (apart_a, face_a) = best_face(a, b, margin)?;
    let (apart_b, face_b) = best_face(b, a, margin)?;
    let best = apart_a.max(apart_b);
    if let Some((apart, normal, ends)) = best_edges(a, b, best + PREFERENCE) {
        if apart > margin {
            return None;
        }
        return Some(edges_touch(a, b, apart, normal, ends));
    }
    if apart_b > apart_a + PREFERENCE {
        let mut touch = faces_touch(b, a, face_b, margin, scratch)?;
        touch.normal = -touch.normal;
        Some(touch)
    } else {
        faces_touch(a, b, face_a, margin, scratch)
    }
}

/// How far two shapes overlap, or less than 0.
pub fn overlap(a: &Hull, b: &Hull) -> f32 {
    let Some((apart, _)) = best_face(a, b, 0.0) else {
        return -1.0;
    };
    let Some((other, _)) = best_face(b, a, 0.0) else {
        return -1.0;
    };
    let best = apart.max(other);
    -best_edges(a, b, best).map_or(best, |(apart, ..)| apart)
}

/// The face of `a` that `b` is farthest in front of.
fn best_face(a: &Hull, b: &Hull, margin: f32) -> Option<(f32, usize)> {
    let mut best = (f32::NEG_INFINITY, 0);
    for (i, (normal, distance)) in a.normals.iter().zip(&a.distances).enumerate() {
        let mut lowest = f32::INFINITY;
        for point in &b.points {
            lowest = lowest.min(normal.dot(*point));
        }
        let apart = lowest - distance;
        if apart > margin {
            return None;
        }
        if apart > best.0 {
            best = (apart, i);
        }
    }
    Some(best)
}

/// The pair of edges with the most space between them, if it is more than `least`.
///
/// Only edges whose neighboring faces cross each other on the sphere of all directions can
/// touch without the shapes overlapping elsewhere, so most pairs need nothing more.
fn best_edges(a: &Hull, b: &Hull, least: f32) -> Option<(f32, Vec3, [usize; 2])> {
    let mut best = least;
    let mut found = None;
    let mut heights = [0.0; MAX_FACES];
    for (i, edge) in a.edges.iter().enumerate() {
        let start = a.point(edge.ends[0]);
        let way = a.point(edge.ends[1]) - start;
        let (left, right) = (
            a.normals[usize::from(edge.left)],
            a.normals[usize::from(edge.right)],
        );
        for (height, normal) in heights.iter_mut().zip(&b.normals) {
            *height = way.dot(*normal);
        }
        for (j, other) in b.edges.iter().enumerate() {
            let (c, d) = (
                heights[usize::from(other.left)],
                heights[usize::from(other.right)],
            );
            if c * d >= 0.0 {
                continue;
            }
            let other_start = b.point(other.ends[0]);
            let other_way = b.point(other.ends[1]) - other_start;
            let (e, f) = (left.dot(other_way), right.dot(other_way));
            if e * f >= 0.0 || c * f >= 0.0 {
                continue;
            }
            let cross = way.cross(other_way);
            let size = cross.length_squared();
            if size < 1e-4 * way.length_squared() * other_way.length_squared() {
                continue;
            }
            let mut normal = cross / size.sqrt();
            if normal.dot(start - a.center) < 0.0 {
                normal = -normal;
            }
            let apart = normal.dot(other_start - start);
            if apart > best {
                best = apart;
                found = Some((apart, normal, [i, j]));
            }
        }
    }
    found
}

fn edges_touch(a: &Hull, b: &Hull, apart: f32, normal: Vec3, ends: [usize; 2]) -> Touch {
    let edge = |hull: &Hull, i: usize| hull.edges[i].ends.map(|end| hull.point(end));
    let ([p, p2], [q, q2]) = (edge(a, ends[0]), edge(b, ends[1]));
    // The closest points of two lines.
    let (u, v, w) = (p2 - p, q2 - q, p - q);
    let (uu, uv, vv) = (u.length_squared(), u.dot(v), v.length_squared());
    let (uw, vw) = (u.dot(w), v.dot(w));
    let below = uu * vv - uv * uv;
    let s = ((uv * vw - vv * uw) / below).clamp(0.0, 1.0);
    let t = ((uu * vw - uv * uw) / below).clamp(0.0, 1.0);
    let point = Point {
        at: (p + u * s + q + v * t) / 2.0,
        apart,
        id: 1 << 31 | (ends[0] as u32) << 8 | ends[1] as u32,
    };
    Touch {
        normal,
        points: [point; MAX_POINTS],
        count: 1,
    }
}

/// Cuts the face of `b` that looks at a face of `a` along the sides of that face.
fn faces_touch(
    a: &Hull,
    b: &Hull,
    face: usize,
    margin: f32,
    scratch: &mut Scratch,
) -> Option<Touch> {
    let Scratch { polygon, clipped } = scratch;
    let (normal, distance) = (a.normals[face], a.distances[face]);
    let facing = facing(b, normal);
    polygon.clear();
    polygon.extend(b.corners(facing).iter().map(|&i| Point {
        at: b.point(i),
        apart: 0.0,
        id: u32::from(i) + 1,
    }));
    let corners = a.corners(face);
    for (i, &corner) in corners.iter().enumerate() {
        let start = a.point(corner);
        let end = a.point(corners[(i + 1) % corners.len()]);
        // Out of the face.
        let out = (end - start).cross(normal);
        let height = |p: &Point| out.dot(p.at - start);
        clipped.clear();
        for (j, here) in polygon.iter().enumerate() {
            let next = &polygon[(j + 1) % polygon.len()];
            let (h, n) = (height(here), height(next));
            if h <= 0.0 {
                clipped.push(*here);
            }
            if h < 0.0 && n > 0.0 || h > 0.0 && n < 0.0 {
                let (low, high) = (here.id.min(next.id), here.id.max(next.id));
                let id = (low.wrapping_mul(31) ^ high.wrapping_mul(1009)).wrapping_mul(97);
                clipped.push(Point {
                    at: here.at.lerp(next.at, h / (h - n)),
                    apart: 0.0,
                    id: (id + i as u32) & 0xff_ffff,
                });
            }
        }
        std::mem::swap(polygon, clipped);
    }
    let faces = (face as u32) << 24 ^ (facing as u32) << 16;
    polygon.retain_mut(|point| {
        point.apart = normal.dot(point.at) - distance;
        // In the middle between the two.
        point.at -= normal * (point.apart / 2.0);
        point.id = (point.id ^ faces) & !(1 << 31);
        point.apart <= margin
    });
    few(normal, polygon)
}

/// For a shape that is behind a face of something thin, and has to come back through it.
/// Everything behind the face counts as solid.
pub fn behind(normal: Vec3, distance: f32, b: &Hull) -> Option<Touch> {
    let corners = b.corners(facing(b, normal)).iter();
    let mut points: Vec<Point> = corners
        .map(|&i| Point {
            at: b.point(i),
            apart: normal.dot(b.point(i)) - distance,
            id: u32::from(i),
        })
        .filter(|point| point.apart < 0.0)
        .collect();
    few(normal, &mut points)
}

/// The face that looks most against a direction.
fn facing(hull: &Hull, normal: Vec3) -> usize {
    let mut best = (f32::INFINITY, 0);
    for (i, other) in hull.normals.iter().enumerate() {
        let dot = normal.dot(*other);
        if dot < best.0 {
            best = (dot, i);
        }
    }
    best.1
}

/// Keeps the deepest point, and those that hold most around it.
fn few(normal: Vec3, all: &mut [Point]) -> Option<Touch> {
    if all.is_empty() {
        return None;
    }
    let mut points = [Point::default(); MAX_POINTS];
    if all.len() <= MAX_POINTS {
        points[..all.len()].copy_from_slice(all);
        return Some(Touch {
            normal,
            points,
            count: all.len(),
        });
    }
    let best = |value: &dyn Fn(&Point) -> f32| {
        let mut best = (f32::NEG_INFINITY, 0);
        for (i, point) in all.iter().enumerate() {
            let value = value(point);
            // The first wins if others are only better by rounding.
            if value > best.0 + 1e-6 {
                best = (value, i);
            }
        }
        all[best.1]
    };
    let first = best(&|p| -p.apart);
    let second = best(&|p| p.at.distance_squared(first.at));
    let side = (second.at - first.at).cross(normal);
    let third = best(&|p| side.dot(p.at - first.at));
    let fourth = best(&|p| -side.dot(p.at - first.at));
    let mut count = 0;
    for point in [first, second, third, fourth] {
        if !points[..count].iter().any(|known| known.id == point.id) {
            points[count] = point;
            count += 1;
        }
    }
    Some(Touch {
        normal,
        points,
        count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;
    use rigid_api::{Place, Solid};

    fn cube(half: f32, position: Vec3, turn: Quat) -> Hull {
        Hull::of_solid(&Solid::Box {
            half: Vec3::splat(half),
            place: Place { position, turn },
        })
        .unwrap()
    }

    fn meet(a: &Hull, b: &Hull, margin: f32) -> Option<Touch> {
        touch(a, b, margin, &mut Scratch::default())
    }

    #[test]
    fn a_box_on_a_floor_touches_with_its_four_corners() {
        let floor = cube(5.0, Vec3::NEG_Z * 5.0, Quat::IDENTITY);
        let on = cube(0.5, Vec3::Z * 0.49, Quat::from_rotation_z(0.3));
        for (touch, sign) in [
            (meet(&floor, &on, 0.02), 1.0),
            (meet(&on, &floor, 0.02), -1.0),
        ] {
            let touch = touch.unwrap();
            assert!(touch.normal.distance(Vec3::Z * sign) < 1e-5);
            assert_eq!(touch.points().len(), 4);
            for point in touch.points() {
                assert!((point.apart + 0.01).abs() < 1e-5);
                assert!((point.at.truncate().length() - 0.5f32.hypot(0.5)).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn crossed_edges_touch_in_one_point() {
        // One lies on its edge along Y, and another above it along X.
        let low = cube(0.5, Vec3::ZERO, Quat::from_rotation_y(0.785));
        let top = 2.0 * 0.5f32.hypot(0.5);
        let above = |gap: f32| cube(0.5, Vec3::Z * (top + gap), Quat::from_rotation_x(0.785));
        for gap in [-0.01, 0.01] {
            let touch = meet(&low, &above(gap), 0.02).unwrap();
            let [point] = touch.points() else {
                panic!("one point");
            };
            assert!(touch.normal.distance(Vec3::Z) < 1e-3);
            assert!((point.apart - gap).abs() < 1e-3, "{}", point.apart);
            assert!(point.at.distance(Vec3::Z * top / 2.0) < 0.01);
        }
        assert!(meet(&low, &above(0.03), 0.02).is_none());
    }

    /// Whatever two boxes do: what is found is a true gap, and the same from both sides.
    #[test]
    fn no_pair_is_judged_differently_from_the_other_side() {
        let (mut touching, mut apart) = (0, 0);
        for i in 0..2000 {
            let n = |k: u32| ((i * 7919 + k * 104_729) % 1000) as f32 / 500.0 - 1.0;
            let turn = |k| Quat::from_xyzw(n(k), n(k + 1), n(k + 2), 1.1).normalize();
            let a = cube(0.3, Vec3::ZERO, turn(1));
            let b = cube(0.2, Vec3::new(n(7), n(8), n(9)) * 0.6, turn(4));
            let (one, other) = (meet(&a, &b, 0.0), meet(&b, &a, 0.0));
            assert_eq!(overlap(&a, &b) > 0.0, overlap(&b, &a) > 0.0);
            // Points of one in the other are the simplest proof.
            let inside = |a: &Hull, b: &Hull| b.points.iter().any(|p| a.distance(*p) < -1e-3);
            if inside(&a, &b) || inside(&b, &a) {
                assert!(one.is_some() && other.is_some(), "{i}");
                assert!(overlap(&a, &b) > 0.0);
            }
            let Some(touch) = one else {
                apart += 1;
                continue;
            };
            touching += 1;
            // Moved by what the deepest point says, they are apart.
            let deepest = touch.points().iter().map(|p| p.apart).fold(0.0, f32::min);
            let moved = b.clone().moved(touch.normal * (-deepest + 0.005));
            assert!(overlap(&a, &moved) <= 0.0, "{i}");
        }
        assert!(touching > 300 && apart > 300, "{touching} {apart}");
    }
}
