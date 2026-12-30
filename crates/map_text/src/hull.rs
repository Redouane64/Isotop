// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The smallest convex shape around some points.

use crate::Mistake;
use crate::shapes::{Options, Outline};
use glam::{DVec3, Vec3};
use map_api::Brush;

pub const MAX_POINTS: usize = 32;
const MIN_POINTS: usize = 4;
/// Points are the same, on one line or in one plane if they are this close to it.
/// Far from the middle of a map, numbers are rounded to almost this.
const NEAR: f64 = 1e-4;
/// Three points that are closer to one line say too little about their plane.
const NARROW: f64 = 1e-3;

pub fn hull(options: &Options) -> Result<Vec<Brush>, Mistake> {
    let mut points: Vec<DVec3> = Vec::new();
    for point in options.points.iter().map(|p| p.as_dvec3()) {
        if points.iter().all(|p| p.distance(point) > NEAR) {
            points.push(point);
        }
    }
    if points.len() < MIN_POINTS {
        return Err(Mistake::new(
            format!("a hull needs {MIN_POINTS} or more different points"),
            "add corners, such as: at 1 0 0",
        ));
    }
    let faces = faces(&points);
    if faces.is_empty() {
        return Err("a hull must not be flat".into());
    }
    let outlines = faces.iter().map(|(normal, corners)| {
        let corners: Vec<Vec3> = corners.iter().map(|p| p.as_vec3()).collect();
        let min = corners.iter().copied().fold(Vec3::MAX, Vec3::min);
        let max = corners.iter().copied().fold(Vec3::MIN, Vec3::max);
        let (u, v) = options.flat(normal.as_vec3(), (min, max));
        Outline {
            corners,
            normals: Vec::new(),
            u,
            v,
        }
    });
    let outlines: Vec<_> = outlines.collect();
    Ok(vec![options.brush(Vec3::ZERO, &outlines, false)?])
}

/// The normal and the corners of each face. Points that are in one plane, or on one
/// edge, give one. None if all points are in one plane.
fn faces(points: &[DVec3]) -> Vec<(DVec3, Vec<DVec3>)> {
    let mut planes: Vec<(DVec3, Vec<usize>)> = Vec::new();
    for (i, a) in points.iter().enumerate() {
        for (j, b) in points.iter().enumerate().skip(i + 1) {
            for c in &points[j + 1..] {
                let longest = a.distance(*b).max(a.distance(*c)).max(b.distance(*c));
                let across = (b - a).cross(c - a);
                if across.length() < NARROW * longest {
                    continue;
                }
                let normal = across.normalize();
                let height = |p: &DVec3| normal.dot(p - a);
                let is_outside = |sign: f64| points.iter().all(|p| height(p) * sign <= NEAR);
                let normal = match (is_outside(1.0), is_outside(-1.0)) {
                    (true, true) => return Vec::new(),
                    (true, false) => normal,
                    (false, true) => -normal,
                    (false, false) => continue,
                };
                let on = (0..points.len()).filter(|&i| height(&points[i]).abs() <= NEAR);
                planes.push((normal, on.collect()));
            }
        }
    }
    // Of planes that are almost the same, the one through the most points counts.
    planes.sort_by_key(|(_, on)| std::cmp::Reverse(on.len()));
    let mut kept: Vec<(DVec3, Vec<usize>)> = Vec::new();
    for (normal, on) in planes {
        let is_same = |(other, known): &(DVec3, Vec<usize>)| {
            other.dot(normal) > 0.0 && on.iter().filter(|p| known.contains(p)).count() > 2
        };
        if !kept.iter().any(is_same) {
            kept.push((normal, on));
        }
    }
    let kept = kept.into_iter().map(|(normal, on)| {
        let on: Vec<DVec3> = on.into_iter().map(|i| points[i]).collect();
        (normal, outline(normal, &on))
    });
    kept.collect()
}

/// The corners around points in one plane, counter-clockwise.
fn outline(normal: DVec3, points: &[DVec3]) -> Vec<DVec3> {
    let middle = points.iter().sum::<DVec3>() / points.len() as f64;
    let furthest = |from: DVec3, among: &mut dyn Iterator<Item = DVec3>| {
        among.max_by(|a, b| a.distance(from).total_cmp(&b.distance(from)))
    };
    let Some(first) = furthest(middle, &mut points.iter().copied()) else {
        return Vec::new();
    };
    let mut corners = vec![first];
    while corners.len() <= points.len() {
        let at = corners[corners.len() - 1];
        // Along an edge, no point is to the right.
        let mut ends = points.iter().copied().filter(|&end| {
            let left = normal.cross(end - at).normalize_or_zero();
            left != DVec3::ZERO && points.iter().all(|p| left.dot(p - at) >= -NEAR)
        });
        match furthest(at, &mut ends) {
            Some(next) if next != first => corners.push(next),
            _ => break,
        }
    }
    corners
}
