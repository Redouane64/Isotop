// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The light on what moves, from the light in the air where it is now.

use crate::changing_light::ChangingLight;
use crate::scene::{bounds, lightmap_at};
use glam::{Vec2, Vec3};
use map_build::{Air, Cube, Part, Reach, SIDES};
use physics_api::Pose;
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
    /// How much more that is than the lightmap shows.
    more: Vec3,
    /// The layers of light that can change it, as positions in `Level::layers`.
    layers: Vec<usize>,
    /// What `relight` got last.
    is_closed: bool,
}

impl Lit {
    /// `reach` is for a map with light that changes.
    pub fn new(part: &Part, page: &[u8], air: &Air, reach: Option<&Reach>) -> Self {
        let mut sides = [0.0; 6];
        for triangle in part.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|i| Vec3::from(part.vertices[i as usize].position));
            let area = (b - a).cross(c - a);
            for (sum, side) in sides.iter_mut().zip(SIDES) {
                *sum += side.dot(area).max(0.0);
            }
        }
        let all: f32 = sides.iter().sum();
        let (min, max) = bounds(part);
        let layers = reach.map(|reach| {
            let corners = part.vertices.iter().map(|v| Vec2::from(v.light_uv));
            let (low, high) = corners.fold((Vec2::MAX, Vec2::MIN), |(low, high), uv| {
                (low.min(uv), high.max(uv))
            });
            let around = (min - OUTSIDE, max + OUTSIDE);
            reach.layers(part.page, (low, high), around)
        });
        let mut lit = Self {
            bounds: (min, max),
            sides: sides.map(|side| if all > 0.0 { side / all } else { 1.0 / 6.0 }),
            home: Vec3::ZERO,
            more: Vec3::ONE,
            layers: layers.unwrap_or_default(),
            is_closed: true,
        };
        lit.relight(part, page, air, true);
        lit
    }

    /// Whether `relight` would find something else, after the light of the map changed.
    pub fn is_old(&self, changing: &ChangingLight, is_closed: bool) -> bool {
        self.is_closed != is_closed || changing.has_changed(&self.layers)
    }

    /// Finds the light where the map puts it again, after the lightmap or the air changed.
    /// While a door lets light through, the air where it was has light that its lightmap never
    /// gets, so `is_closed` is false.
    pub fn relight(&mut self, part: &Part, page: &[u8], air: &Air, is_closed: bool) {
        self.is_closed = is_closed;
        let corners = part.vertices.iter();
        let shown: Vec3 = corners.map(|v| lightmap_at(page, v.light_uv.into())).sum();
        let shown = shown / part.vertices.len().max(1) as f32;
        if !is_closed {
            self.home = shown * self.more;
            return;
        }
        // A door that the map puts inside a wall is much darker than the air there.
        self.home = match self.light(Pose::HOME, air) {
            Some(light) if shown.element_sum() > light.element_sum() / 2.0 => light,
            _ => shown,
        };
        let more = self.home / shown.max(Vec3::splat(1e-3));
        self.more = more.clamp(Vec3::ZERO, Vec3::splat(MAX_TINT));
    }

    /// The light in the air after it moved, on its sides together.
    fn light(&self, pose: Pose, air: &Air) -> Option<Vec3> {
        let (min, max) = self.bounds;
        let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0);
        let (mut sum, mut all) = (Vec3::ZERO, 0.0);
        for (i, share) in self.sides.into_iter().enumerate() {
            if share == 0.0 {
                continue;
            }
            let faces = pose.turn() * SIDES[i];
            for place in in_front(middle, half, i) {
                if let Some(cube) = air.light(pose.apply(place)) {
                    sum += light_on(&cube, faces) * share;
                    all += share;
                }
            }
        }
        (all > 0.0).then(|| sum / all)
    }

    /// What its lightmap has to be multiplied with after it moved, and what comes
    /// on top.
    pub fn at(&self, pose: Pose, air: &Air) -> (Vec3, Vec3) {
        let now = self.light(pose, air);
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

/// The light on a surface that looks this way, between that on the three sides around it.
fn light_on(cube: &Cube, normal: Vec3) -> Vec3 {
    let sides = SIDES.iter().zip(cube);
    let sides = sides.filter(|(side, _)| side.dot(normal) > 0.0);
    sides
        .map(|(side, light)| *light * side.dot(normal).powi(2))
        .sum()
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
    let on = |normal| light_on(&cube, normal);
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
    use glam::Quat;
    use map_build::{Quality, Settings};
    use std::f32::consts::FRAC_PI_2;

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

    /// The light on a box with this size in the middle of a dark room, whose lamp is at
    /// one end.
    fn panel(half: Vec3) -> (Lit, Air) {
        let [x, y, z] = half.to_array();
        let map = format!(
            "isotope-map 1
spawn at 0 -2 0
light at 3.5 0 2 color 255 255 255 brightness 20 radius 9
box min -4 -4 -0.2 max 4 4 0 texture a
box min -4 -4 4 max 4 4 4.2 texture a
box min -4 -4.2 0 max 4 -4 4 texture a
box min -4 4 0 max 4 4.2 4 texture a
box min -4.2 -4 0 max -4 4 4 texture a
box min 4 -4 0 max 4.2 4 4 texture a
box min -{x} -{y} {} max {x} {y} {} texture a entity panel
entity panel name panel",
            2.0 - z,
            2.0 + z
        );
        let map = map_text::parse(map.as_bytes()).unwrap();
        let level = map_build::build(&map, &[], Settings::new(Quality::Preview)).unwrap();
        let is_panel = |part: &&Part| part.mover.is_some();
        let part = level.parts.iter().find(is_panel).unwrap();
        (
            Lit::new(part, &level.pages[part.page], &level.air, None),
            level.air,
        )
    }

    #[test]
    fn a_turned_thing_gets_the_light_on_the_sides_as_they_face_now() {
        let (along, air) = panel(Vec3::new(1.0, 0.05, 1.0));
        let (across, _) = panel(Vec3::new(0.05, 1.0, 1.0));
        let turn = Quat::from_rotation_z(FRAC_PI_2);
        let turned = Pose::new(Vec3::ZERO, turn, Vec3::Z).unwrap();
        let light = |lit: &Lit, pose| lit.light(pose, &air).unwrap().x;
        let expected = light(&across, Pose::HOME);
        let shown = light(&along, turned);
        assert!((shown - expected).abs() < 1e-3, "{shown} {expected}");
        // The whole side now faces the lamp, or away from it.
        let before = light(&along, Pose::HOME);
        assert!((shown - before).abs() > 0.1 * before, "{shown} {before}");
    }
}
