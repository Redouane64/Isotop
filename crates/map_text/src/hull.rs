// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The smallest convex shape around some points.

use crate::shapes::{self, Options, Outline};
use crate::{Mistake, Words};
use glam::{DVec3, Vec3};
use map_api::Brush;
use map_api::hull::{NEAR, faces};
use std::borrow::Cow;

const MIN_POINTS: usize = 4;
/// How far a side can look away from the direction that a map calls it by, as the
/// distance between directions that are 1 long. These are 2 degrees.
const MAX_OFF: f64 = 0.034905;
const MAX_WAY: f32 = 1000.0;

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
