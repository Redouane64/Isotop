// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The light on what moves, from the light in the air where it is now.

use crate::scene::bounds;
use glam::Vec3;
use map_build::{Air, Cube, Part, SIDES};
use map_visibility::Visibility;
use render_api::ModelLight;
use std::collections::HashMap;

/// Where the light on models comes from if it is the same on all sides: mostly
/// from above.
const ABOVE: Vec3 = Vec3::new(0.35, -0.35, 0.87);
/// The light where nothing is known about it.
const UNKNOWN: Cube = [Vec3::splat(0.6); 6];
/// How much brighter a lightmap may become. The rest is added evenly, because
/// dark lightmaps have few shades.
const MAX_TINT: f32 = 2.0;

/// The boxes around whole movers, so that all their parts change together.
pub(crate) fn mover_bounds(parts: &[Part]) -> HashMap<usize, (Vec3, Vec3)> {
    let mut all = HashMap::new();
    for part in parts {
        if let Some(mover) = part.mover {
            let (min, max) = bounds(part);
            let whole = all.entry(mover).or_insert((min, max));
            *whole = (whole.0.min(min), whole.1.max(max));
        }
    }
    all
}

/// What decides how the light on a part of a mover changes.
pub(crate) struct Lit {
    /// The box around the mover, where the map puts it.
    bounds: (Vec3, Vec3),
    /// How much of the part looks along each of `SIDES`, together 1.
    sides: [f32; 6],
    /// The light there, which the lightmap already has.
    home: Option<Vec3>,
}

impl Lit {
    pub fn new(part: &Part, bounds: (Vec3, Vec3), air: &Air, visibility: &Visibility) -> Self {
        let mut sides = [0.0; 6];
        for triangle in part.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|i| Vec3::from(part.vertices[i as usize].position));
            let area = (b - a).cross(c - a);
            for (sum, side) in sides.iter_mut().zip(SIDES) {
                *sum += side.dot(area).max(0.0);
            }
        }
        let all: f32 = sides.iter().sum();
        let mut lit = Self {
            bounds,
            sides: sides.map(|side| if all > 0.0 { side / all } else { 1.0 / 6.0 }),
            home: None,
        };
        lit.home = lit.light(Vec3::ZERO, air, Some(visibility));
        lit
    }

    /// The light in the air after it moved, on its sides together.
    fn light(&self, moved: Vec3, air: &Air, visibility: Option<&Visibility>) -> Option<Vec3> {
        let (min, max) = (self.bounds.0 + moved, self.bounds.1 + moved);
        let places = (0..8).map(|i| {
            let part = Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32);
            min + (max - min) * (0.25 + part * 0.5)
        });
        let (mut sum, mut count) = (Vec3::ZERO, 0.0);
        for cube in places.filter_map(|place| air.light(place, visibility)) {
            let sides = cube.iter().zip(self.sides);
            sum += sides.map(|(light, share)| light * share).sum::<Vec3>();
            count += 1.0;
        }
        (count > 0.0).then(|| sum / count)
    }

    /// What its lightmap has to be multiplied with after it moved, and what comes
    /// on top.
    pub fn at(&self, moved: Vec3, air: &Air, visibility: Option<&Visibility>) -> (Vec3, Vec3) {
        match (self.home, self.light(moved, air, visibility)) {
            (Some(home), Some(now)) => change(home, now),
            _ => (Vec3::ONE, Vec3::ZERO),
        }
    }
}

fn change(home: Vec3, now: Vec3) -> (Vec3, Vec3) {
    let tint = (now / home.max(Vec3::splat(1e-3))).min(Vec3::splat(MAX_TINT));
    (tint, (now - home * tint).max(Vec3::ZERO))
}

/// How the light at a place shines on a model.
pub(crate) fn model_light(cube: Option<Cube>) -> ModelLight {
    let cube = cube.unwrap_or(UNKNOWN);
    let bright = cube.map(|light| light.element_sum() / 3.0);
    let way = Vec3::new(
        bright[0] - bright[1],
        bright[2] - bright[3],
        bright[4] - bright[5],
    );
    let average = bright.iter().sum::<f32>() / 6.0;
    let towards = (way + ABOVE * average.max(1e-3) * 0.2).normalize_or(ABOVE.normalize());
    // Between the three sides that a surface looks along.
    let on = |normal: Vec3| -> Vec3 {
        let sides = SIDES.iter().zip(cube);
        let sides = sides.filter(|(side, _)| side.dot(normal) > 0.0);
        sides
            .map(|(side, light)| light * side.dot(normal).powi(2))
            .sum()
    };
    // A bit less, so that the shape can also be seen in even light.
    let shadow = on(-towards) * 0.75;
    ModelLight {
        towards,
        shadow,
        direct: (on(towards) - shadow).max(Vec3::ZERO),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_changes_evenly_and_never_jumps() {
        let home = Vec3::splat(0.2);
        let mut last = 0.0;
        for i in 0..=200 {
            let now = i as f32 * 0.01;
            let (tint, added) = change(home, Vec3::splat(now));
            assert!(tint.x <= MAX_TINT);
            let shown = (home * tint + added).x;
            assert!((shown - now).abs() < 1e-5 && shown >= last);
            last = shown;
        }
        assert_eq!(change(home, home), (Vec3::ONE, Vec3::ZERO));
        // Not even without any light at home.
        assert_eq!(change(Vec3::ZERO, Vec3::ONE).1, Vec3::ONE);
    }

    #[test]
    fn models_are_bright_where_the_light_comes_from() {
        let mut cube = [Vec3::splat(0.1); 6];
        cube[1] = Vec3::ONE;
        let light = model_light(Some(cube));
        assert!(light.towards.x < -0.9, "{light:?}");
        assert!(light.direct.x > 0.7 && light.shadow.x < 0.15, "{light:?}");
        let dark = model_light(Some([Vec3::ZERO; 6]));
        assert_eq!((dark.shadow, dark.direct), (Vec3::ZERO, Vec3::ZERO));
        assert!(dark.towards.is_normalized());
    }
}
