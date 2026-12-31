// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The smallest convex shape around some points.

use crate::shapes::{self, Options, Outline};
use crate::{Mistake, Words};
use glam::{DVec3, Vec3};
use map_api::Brush;
use std::borrow::Cow;

pub const MAX_POINTS: usize = 32;
const MIN_POINTS: usize = 4;
/// Points are the same, on one line or in one plane if they are this close to it.
/// Far from the middle of a map, numbers are rounded to almost this.
const NEAR: f64 = 1e-4;
/// Three points that are closer to one line say too little about their plane.
const NARROW: f64 = 1e-3;
/// How far a side can look away from the direction that a map calls it by, as the
/// distance between directions that are 1 long. These are 2 degrees.
const MAX_OFF: f64 = 0.034905;
const MAX_WAY: f32 = 1000.0;

const _: () = assert!(
    MAX_POINTS <= u32::BITS as usize,
    "faces() has a bit for each"
);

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
    let normals: Vec<DVec3> = faces.iter().map(|(normal, _)| *normal).collect();
    let sides = side_names(options, &normals)?;
    let outlines = faces.iter().zip(&sides).map(|((normal, corners), side)| {
        let corners: Vec<Vec3> = corners.iter().map(|p| p.as_vec3()).collect();
        let min = corners.iter().copied().fold(Vec3::MAX, Vec3::min);
        let max = corners.iter().copied().fold(Vec3::MIN, Vec3::max);
        let (texture, lay) = options.side(side.as_deref());
        let (u, v) = lay.flat(normal.as_vec3(), (min, max));
        Outline {
            corners,
            texture,
            normals: Vec::new(),
            u,
            v,
        }
    });
    let outlines: Vec<_> = outlines.collect();
    let mut brush = options.brush(Vec3::ZERO, &outlines, false)?;
    let mut sides = sides.into_iter();
    brush.name_sides(|_| sides.next().flatten());
    Ok(vec![brush])
}

/// Three numbers in one word, such as `0.7,0,0.7`, as a direction that is 1 long.
pub fn direction(word: &str, what: &str) -> Result<DVec3, String> {
    let parts: Vec<&str> = word.splitn(4, ',').collect();
    let ([x, y, z], false) = (&parts[..], parts.contains(&"")) else {
        return Err(format!(
            "{what} must have three numbers, such as 0.7,0,0.7, not {word:?}"
        ));
    };
    let number = |part: &str| Words(part).number(what, -MAX_WAY, MAX_WAY).map(f64::from);
    let way = DVec3::new(number(x)?, number(y)?, number(z)?);
    way.try_normalize()
        .ok_or_else(|| format!("{what} must not be 0,0,0"))
}

/// The side that looks most the way that a word says.
fn nearest(word: &str, normals: &[DVec3]) -> Option<usize> {
    let way = match shapes::axis(word) {
        Some(axis) => axis.as_dvec3(),
        None => direction(word, "").ok()?,
    };
    let off = normals.iter().map(|normal| normal.distance(way));
    let (side, off) = off.enumerate().min_by(|a, b| a.1.total_cmp(&b.1))?;
    (off <= MAX_OFF).then_some(side)
}

/// What the map calls each side: the word that it has for it already, or a short one.
fn side_names(
    options: &Options,
    normals: &[DVec3],
) -> Result<Vec<Option<Cow<'static, str>>>, Mistake> {
    let mut names: Vec<Option<Cow<str>>> = vec![None; normals.len()];
    for word in options.named_sides() {
        let Some(side) = nearest(word, normals) else {
            let all: Vec<_> = (0..normals.len())
                .filter_map(|i| name(i, normals))
                .collect();
            let all: Vec<&str> = all.iter().map(Cow::as_ref).collect();
            return Err(shapes::no_side(word, &all));
        };
        // Tools look for the name of a side in the line, so it must have only one.
        if let Some(other) = &names[side] {
            return Err(Mistake::new(
                format!("{other} and {word} are the same side"),
                "write the same word for a side each time",
            ));
        }
        names[side] = Some(String::from(word).into());
    }
    let names = names.into_iter().enumerate();
    Ok(names
        .map(|(i, known)| known.or_else(|| name(i, normals)))
        .collect())
}

/// The shortest word that means this side and no other. None if another looks almost
/// exactly the same way.
fn name(side: usize, normals: &[DVec3]) -> Option<Cow<'static, str>> {
    let mut words = (3..=7).map(|digits| {
        let scale = 10f64.powi(digits);
        // Without the difference between 0 and -0.
        let way = (normals[side] * scale).round() / scale + 0.0;
        match shapes::axis_name(way.as_vec3()) {
            Some(name) => Cow::Borrowed(name),
            None => Cow::Owned(format!("{},{},{}", way.x, way.y, way.z)),
        }
    });
    words.find(|word| nearest(word, normals) == Some(side))
}

/// The normal and the corners of each face. Points that are in one plane, or on one
/// edge, give one. None if all points are in one plane.
fn faces(points: &[DVec3]) -> Vec<(DVec3, Vec<DVec3>)> {
    find_faces(points, &mut 0)
}

/// Counts how often it compares all points with a plane.
fn find_faces(points: &[DVec3], passes: &mut usize) -> Vec<(DVec3, Vec<DVec3>)> {
    let furthest = points.iter().map(|p| p.distance(points[0]));
    let size = 2.0 * furthest.fold(0.0, f64::max);
    // Any three points of a plane give nearly the same plane if all of its points are
    // this close to it. The narrowest triangle multiplies what they are off by.
    let even = NEAR / 2.0 / (4.0 / NARROW * size + 1.0);
    // Planes that stay the same whichever three of their points give them.
    let mut done: Vec<(DVec3, u32)> = Vec::new();
    // Each bit stands for a point.
    let mut planes: Vec<(DVec3, u32)> = Vec::new();
    for (i, a) in points.iter().enumerate() {
        for (j, b) in points.iter().enumerate().skip(i + 1) {
            for (k, c) in points.iter().enumerate().skip(j + 1) {
                let longest = a.distance(*b).max(a.distance(*c)).max(b.distance(*c));
                let across = (b - a).cross(c - a);
                if across.length() < NARROW * longest {
                    continue;
                }
                let normal = across.normalize();
                let three = 1 << i | 1 << j | 1 << k;
                if let Some((known, on)) = done.iter().find(|(_, on)| on & three == three) {
                    planes.push((normal * known.dot(normal).signum(), *on));
                    continue;
                }
                *passes += 1;
                let (mut on, mut above, mut below) = (0, false, false);
                let mut is_done = true;
                for (i, p) in points.iter().enumerate() {
                    let height = normal.dot(p - a);
                    above |= height > NEAR;
                    below |= height < -NEAR;
                    if above && below {
                        break;
                    }
                    on |= u32::from(height.abs() <= NEAR) << i;
                    is_done &= height.abs() <= even || height.abs() >= 2.0 * NEAR;
                }
                let normal = match (above, below) {
                    (false, false) => return Vec::new(),
                    (false, true) => normal,
                    (true, false) => -normal,
                    (true, true) => continue,
                };
                planes.push((normal, on));
                if is_done {
                    done.push((normal, on));
                }
            }
        }
    }
    // Of planes that are almost the same, the one through the most points counts.
    planes.sort_by_key(|(_, on)| std::cmp::Reverse(on.count_ones()));
    let mut kept: Vec<(DVec3, u32)> = Vec::new();
    for (normal, on) in planes {
        let is_same = |(other, known): &(DVec3, u32)| {
            other.dot(normal) > 0.0 && (on & known).count_ones() > 2
        };
        if !kept.iter().any(is_same) {
            kept.push((normal, on));
        }
    }
    let kept = kept.into_iter().map(|(normal, on)| {
        let on = (0..points.len()).filter(|i| on & 1 << i != 0);
        let on: Vec<DVec3> = on.map(|i| points[i]).collect();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_points_in_one_plane_are_little_work() {
        let ring = (0..31).map(|i| {
            let angle = f64::from(i) * std::f64::consts::TAU / 31.0;
            DVec3::new(3.0 * angle.cos(), 3.0 * angle.sin(), 0.0)
        });
        let points: Vec<DVec3> = ring.chain([DVec3::Z]).collect();
        let mut passes = 0;
        let faces = find_faces(&points, &mut passes);
        assert_eq!(faces.len(), 32);
        // One for the ring, and one for each two of its points with the tip. There are
        // 4960 ways to choose three points.
        assert_eq!(passes, 1 + 31 * 30 / 2);
    }
}
