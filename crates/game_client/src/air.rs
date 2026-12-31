// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The light on what moves, from the light in the air where it is now.

use crate::scene::{bounds, lightmap_at, moved_box};
use glam::{Mat3A, Mat4, Vec3};
use map_build::{Air, Cube, Part, SIDES};
use render_api::ModelLight;

/// Where the light on models comes from if it is the same on all sides: mostly
/// from above.
const ABOVE: Vec3 = Vec3::new(0.35, -0.35, 0.87);
/// The light where nothing is known about it.
const UNKNOWN: Cube = [Vec3::splat(0.6); 6];
/// How much brighter a lightmap may become. The rest is added evenly, because
/// dark lightmaps have few shades.
const MAX_TINT: f32 = 2.0;

/// How far from a surface the light on it is looked up.
const OUTSIDE: f32 = 0.4;

/// What decides how the light on a part of a mover changes.
pub(crate) struct Lit {
    /// The box around the part, where the map puts it.
    bounds: (Vec3, Vec3),
    /// How much of the part looks along each of `SIDES`, together 1.
    sides: [f32; 6],
    /// The light there, which the lightmap already has.
    home: Vec3,
}

impl Lit {
    pub fn new(part: &Part, page: &[u8], air: &Air) -> Self {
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
            bounds: bounds(part),
            sides: sides.map(|side| if all > 0.0 { side / all } else { 1.0 / 6.0 }),
            home: Vec3::ZERO,
        };
        let corners = part.vertices.iter();
        let shown: Vec3 = corners.map(|v| lightmap_at(page, v.light_uv.into())).sum();
        let shown = shown / part.vertices.len().max(1) as f32;
        // A door that the map puts inside a wall is much darker than the air there.
        lit.home = match lit.light(Mat4::IDENTITY, air) {
            Some(light) if shown.element_sum() > light.element_sum() / 2.0 => light,
            _ => shown,
        };
        lit
    }

    /// How much of it looks along each of `SIDES` after it moved.
    fn sides(&self, moved: Mat4) -> [f32; 6] {
        if Mat3A::from_mat4(moved) == Mat3A::IDENTITY {
            return self.sides;
        }
        let normals = SIDES.map(|side| moved.transform_vector3(side));
        // The squares are 1 together, so nothing is lost or counted twice.
        SIDES.map(|side| {
            let shares = normals.iter().zip(self.sides);
            shares
                .map(|(normal, share)| share * normal.dot(side).max(0.0).powi(2))
                .sum()
        })
    }

    /// The light in the air after it moved, on its sides together.
    fn light(&self, moved: Mat4, air: &Air) -> Option<Vec3> {
        let (min, max) = moved_box(moved, self.bounds);
        let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0);
        let (mut sum, mut all) = (Vec3::ZERO, 0.0);
        for (i, share) in self.sides(moved).into_iter().enumerate() {
            if share == 0.0 {
                continue;
            }
            for place in in_front(middle, half, i) {
                if let Some(cube) = air.light(place) {
                    sum += cube[i] * share;
                    all += share;
                }
            }
        }
        (all > 0.0).then(|| sum / all)
    }

    /// What its lightmap has to be multiplied with after it moved, and what comes
    /// on top.
    pub fn at(&self, moved: Mat4, air: &Air) -> (Vec3, Vec3) {
        let now = self.light(moved, air);
        now.map_or((Vec3::ONE, Vec3::ZERO), |now| change(self.home, now))
    }
}

/// Four places in front of a side of a box, which is a position in `SIDES`.
fn in_front(middle: Vec3, half: Vec3, side: usize) -> impl Iterator<Item = Vec3> {
    let front = middle + SIDES[side] * (half + OUTSIDE);
    let axis = side / 2;
    let across = Vec3::AXES[(axis + 1) % 3] * half / 2.0;
    let along = Vec3::AXES[(axis + 2) % 3] * half / 2.0;
    let around = [across, -across].map(|across| [across + along, across - along]);
    around.into_iter().flatten().map(move |away| front + away)
}

/// The light on something as large as a box, whose middle can be inside of something
/// solid.
pub(crate) fn light_around((min, max): (Vec3, Vec3), air: &Air) -> Option<Cube> {
    let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0);
    let known = |side| -> Vec<Cube> {
        let places = in_front(middle, half, side);
        places.filter_map(|place| air.light(place)).collect()
    };
    around(&std::array::from_fn(known)).or_else(|| air.light(middle))
}

/// Each side gets the light in front of it. One that stands on a floor or at a wall gets
/// what shines the same way in front of the others.
fn around(known: &[Vec<Cube>; 6]) -> Option<Cube> {
    let all = known.concat();
    let average = |cubes: &[Cube], side: usize| {
        cubes.iter().map(|cube| cube[side]).sum::<Vec3>() / cubes.len() as f32
    };
    (!all.is_empty()).then(|| {
        std::array::from_fn(|side| match &known[side][..] {
            [] => average(&all, side),
            in_front => average(in_front, side),
        })
    })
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
    fn a_side_without_light_in_front_gets_that_of_the_others() {
        let even = |light| [Vec3::splat(light); 6];
        let mut known: [Vec<Cube>; 6] = Default::default();
        assert_eq!(around(&known), None);
        known[0] = vec![even(1.0), even(3.0)];
        known[5] = vec![even(5.0)];
        let light = around(&known).unwrap().map(|light| light.x);
        assert_eq!(light, [2.0, 3.0, 3.0, 3.0, 3.0, 5.0]);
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
