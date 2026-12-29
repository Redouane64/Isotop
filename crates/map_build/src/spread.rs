// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Points and directions that are spread evenly, but not in rows. They are the
//! same for every place in a map, so that light changes smoothly from one to the
//! next.

use glam::{Vec2, Vec3};

/// Spreads points over a square or a cube, from 0 to 1. These are powers of the
/// numbers that solve x³ = x + 1 and x⁴ = x + 1.
const SQUARE: [f64; 2] = [0.754_877_666_246_692_7, 0.569_840_290_998_053_2];
const CUBE: [f64; 3] = [
    0.819_172_513_396_164_5,
    0.671_043_606_703_789_3,
    0.549_700_477_901_970_3,
];

fn spread(step: f64, i: usize) -> f32 {
    (0.5 + step * i as f64).fract() as f32
}

pub fn in_square() -> impl Iterator<Item = Vec2> {
    (0..).map(|i| Vec2::from(SQUARE.map(|step| spread(step, i))))
}

/// In a ball around zero with a radius of 1.
pub fn in_ball() -> impl Iterator<Item = Vec3> {
    let points = (0..).map(|i| Vec3::from(CUBE.map(|step| spread(step, i))) * 2.0 - 1.0);
    points.filter(|p| p.length_squared() <= 1.0)
}

/// Directions of the light that reaches a surface that looks along +Z. There are
/// more where it counts more.
pub fn upwards(count: usize) -> Vec<Vec3> {
    let disc = in_square().map(|p| p * 2.0 - 1.0);
    let disc = disc.filter(|p| p.length_squared() < 0.999);
    disc.map(|p| p.extend((1.0 - p.length_squared()).sqrt()))
        .take(count)
        .collect()
}
