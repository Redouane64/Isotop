// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows a moved light soon. Light adds up, so in a finished map it is enough to
//! take away what the light gave directly, and to add what it gives now.
//!
//! What other surfaces reflect, and the light in the air, stay as they were. So
//! this only bridges the time until everything is calculated.

use crate::pieces;
use crate::solve::{Lights, Solver, Water};
use crate::workers::Workers;
use crate::{Level, PAGE_SIZE, Quality, Surface, assemble, file};
use glam::{Vec2, Vec3};
use map_api::{Light, Map};
use render_api::MAX_LIGHT;
use std::collections::HashMap;
use std::time::Instant;

/// A map with its light.
pub struct Lit {
    map: Map,
    /// Everything but its lights that the light depends on.
    still: Vec<u8>,
    quality: Quality,
    level: Level,
}

impl Lit {
    /// `level` is what `build` or `light` made of the rest.
    pub fn new(map: &Map, surfaces: &[Surface], quality: Quality, level: &Level) -> Self {
        Self {
            map: map.clone(),
            still: still(map, surfaces),
            quality,
            level: level.clone(),
        }
    }

    /// The light of a map where only lights are different, moved or not. Fails if
    /// anything else is, or if `on_progress` returns false.
    pub fn relight(
        &self,
        map: &Map,
        surfaces: &[Surface],
        threads: usize,
        on_progress: impl FnMut(f32) -> bool,
    ) -> Result<Level, &'static str> {
        self.relight_with_work(map, surfaces, threads, on_progress)
            .map(|(level, _)| level)
    }

    fn relight_with_work(
        &self,
        map: &Map,
        surfaces: &[Surface],
        threads: usize,
        mut on_progress: impl FnMut(f32) -> bool,
    ) -> Result<(Level, u64), &'static str> {
        if still(map, surfaces) != self.still {
            return Err("more than lights has changed");
        }
        let can_change = |map: &Map| {
            map.lights.iter().any(|light| light.entity.is_some())
                || map.movers.iter().any(|mover| !mover.shadows.is_empty())
        };
        if can_change(map) || can_change(&self.map) || !self.level.layers.is_empty() {
            return Err("its light can change while the game runs");
        }
        let start = Instant::now();
        // The points are only in the same places with the old lights.
        let (waters, visibility) = (Water::all(&self.map), &self.level.visibility);
        let solver = Solver::new(&self.map, &waters, surfaces, self.quality, visibility)?;
        let mut workers = Workers {
            threads,
            on_progress: &mut on_progress,
            done: 0.0,
            work: 0,
        };
        let gone = solver.lights_alone(&missing(&self.map.lights, &map.lights), &mut workers)?;
        let new = solver.lights_alone(&missing(&map.lights, &self.map.lights), &mut workers)?;
        let (mut lights, is_unseen): (Vec<_>, Vec<_>) =
            read(&self.level, &solver).into_iter().unzip();
        for ((lights, gone), new) in lights.iter_mut().zip(gone).zip(new) {
            if let (Some(lights), Some(gone), Some(new)) = (lights, gone, new) {
                for ((light, gone), new) in lights.iter_mut().zip(gone).zip(new) {
                    *light = (*light - gone + new).max(Vec3::ZERO);
                }
            }
        }
        let mut level = assemble(map, &solver, lights, Vec::new(), visibility, &is_unseen)?;
        level.air = self.level.air.clone();
        tracing::info!(
            work = workers.work,
            seconds = start.elapsed().as_secs_f32(),
            "moved lights of the map"
        );
        Ok((level, workers.work))
    }
}

fn still(map: &Map, surfaces: &[Surface]) -> Vec<u8> {
    let mut map = map.clone();
    map.lights.clear();
    let mut bytes = file::describe(&map, surfaces);
    // Where players can get decides what is visible from where.
    let spawns = map.spawns.iter().flat_map(|s| s.position.to_array());
    bytes.extend(spawns.flat_map(f32::to_le_bytes));
    bytes
}

/// The lights that are not in the other list, wherever they are in the file.
fn missing(lights: &[Light], other: &[Light]) -> Vec<Light> {
    let without_line = |light: &Light| Light {
        line: None,
        ..*light
    };
    let mut other = other.to_vec();
    let mut missing = lights.to_vec();
    missing.retain(|light| {
        let same = other
            .iter()
            .position(|o| without_line(o) == without_line(light));
        same.map(|i| other.swap_remove(i)).is_none()
    });
    missing
}

/// The light on each sheet of the solver that made the level, from its lightmaps.
/// `None` where another shape covers it. Also whether nobody can ever see it.
fn read(level: &Level, solver: &Solver) -> Vec<(Option<Lights>, bool)> {
    let key = |corners: [Vec3; 3]| corners.map(|corner| corner.to_array().map(f32::to_bits));
    let mut places: HashMap<_, Vec<(usize, usize)>> = HashMap::new();
    for (i, part) in level.parts.iter().enumerate() {
        for (first, corners) in part.vertices.windows(3).enumerate() {
            let corners = [0, 1, 2].map(|i| Vec3::from(corners[i].position));
            places.entry(key(corners)).or_default().push((i, first));
        }
    }
    let sheets = solver.sheets.iter().zip(&solver.outlines);
    let sheets = sheets.map(|(sheet, outline)| {
        let mut corners = outline.clone();
        pieces::triangles(&mut corners);
        let is_same = |(part, _): &&(usize, usize)| {
            let part = &level.parts[*part];
            part.mover == sheet.piece.mover
                && part.water == solver.water(sheet)
                && part.texture == solver.face(sheet).paint.texture
        };
        let found = places.get(&key([corners[0], corners[1], corners[2]]))?;
        let &(part, first) = found.iter().find(is_same)?;
        let part = &level.parts[part];
        let vertices = part.vertices.get(first..first + corners.len())?;
        let place = |light_uv: [f32; 2]| Vec2::from(light_uv) * PAGE_SIZE as f32 - 0.5;
        let start = place(vertices[0].light_uv);
        let light = |x: usize, y: usize| {
            let at = (y * PAGE_SIZE as usize + x) * 4;
            let rgb = level.pages[part.page].get(at..at + 3)?;
            let root = Vec3::from([0, 1, 2].map(|i| f32::from(rgb[i]))) / 255.0 * MAX_LIGHT;
            Some(root * root)
        };
        let (width, height) = (sheet.grid.width, sheet.grid.height);
        if vertices.iter().all(|v| v.light_uv == vertices[0].light_uv) {
            let light = light(start.x as usize, start.y as usize)?;
            return Some((vec![light; width * height], part.is_unseen()));
        }
        let last = Vec2::new(width as f32, height as f32) - 1.0;
        let corner = start - sheet.locate(corners[0]).clamp(Vec2::ZERO, last);
        let [left, top] = corner.round().to_array().map(|n| n as usize);
        let points = (0..height).flat_map(|y| (0..width).map(move |x| (left + x, top + y)));
        let lights = points.map(|(x, y)| light(x, y)).collect::<Option<_>>()?;
        Some((lights, part.is_unseen()))
    });
    let sheets = sheets.map(|sheet| {
        sheet.map_or((None, false), |(lights, is_unseen)| {
            (Some(lights), is_unseen)
        })
    });
    sheets.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::tests::{ball, map as with_models, slab};
    use crate::{Settings, calculate};
    use map_visibility::Visibility;

    const SETTINGS: Settings = Settings {
        quality: Quality::Preview,
        threads: 2,
    };

    /// Two rooms with a wall in between that has a hole.
    fn map(lights: &str) -> Map {
        let text = format!(
            "isotope-map 1\nspawn at 0 0 0\nambient 10 10 10\n\
             sun direction 0.2 0.1 -1 color 90 90 90\n\
             box min -6 -6 -1 max 6 6 0 texture floor\n\
             box min -1 -6 0 max 0 2 3 texture wall\n\
             box min 2 2 0 max 3 3 1 texture crate turn 30\n\
             box min 3 -3 1 max 4 -2 1.2 texture shelf\n{lights}"
        );
        map_text::parse(text.as_bytes()).unwrap()
    }

    fn build(map: &Map) -> Level {
        calculate(map, &[], SETTINGS, |_| true).unwrap()
    }

    /// The furthest that two of their pixels are apart, and how far on average.
    fn difference(a: &Level, b: &Level, map: &Map) -> (f32, f32) {
        let waters = Water::all(map);
        let solver = Solver::new(map, &waters, &[], SETTINGS.quality, &a.visibility).unwrap();
        let [a, b] = [a, b].map(|level| read(level, &solver));
        let points =
            |lights: Vec<(Option<Lights>, bool)>| lights.into_iter().filter_map(|l| l.0).flatten();
        let pairs = points(a).zip(points(b));
        let apart = pairs.map(|(a, b)| (crate::solve::root(a) - crate::solve::root(b)).abs());
        let apart: Vec<f32> = apart.map(|difference| difference.max_element()).collect();
        assert!(apart.len() > 1000, "{} points", apart.len());
        let sum: f32 = apart.iter().sum();
        let most = apart.iter().copied().fold(0.0, f32::max);
        (most, sum / apart.len() as f32)
    }

    #[test]
    fn a_map_without_a_change_stays_as_it_is() {
        let map = map("light at 3 0 2.5 radius 8");
        let level = build(&map);
        let lit = Lit::new(&map, &[], SETTINGS.quality, &level);
        let same = lit.relight(&map, &[], 2, |_| true).unwrap();
        assert!(same.pages == level.pages, "the lightmaps are different");
        assert_eq!(same.parts.len(), level.parts.len());
    }

    #[test]
    fn a_moved_light_is_nearly_as_when_everything_is_calculated() {
        let others = "light at -4 -4 2 radius 6 color 255 90 90\n";
        let before = map(&format!("{others}light at 3 0 2.5 radius 8"));
        let after = map(&format!("light at 3 3.5 2 radius 8\n{others}"));
        let old = build(&before);
        let lit = Lit::new(&before, &[], SETTINGS.quality, &old);
        let shown = lit.relight(&after, &[], 2, |_| true).unwrap();
        let right = build(&after);
        let (_, wrong) = difference(&old, &right, &after);
        let (_, left) = difference(&shown, &right, &after);
        assert!(left < wrong / 8.0, "{left} of {wrong}");
    }

    #[test]
    fn the_shadow_of_a_model_moves_with_the_light() {
        let map = |light: &str| {
            let floor = "box min -6 -6 -1 max 6 6 0 texture floor";
            let shape = slab(Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.1));
            with_models(&format!("{floor}\nmodel a at 0 0 1\n{light}"), shape)
        };
        let (before, after) = (
            map("light at -2 0 3 radius 12"),
            map("light at 2 1 3 radius 12"),
        );
        let old = build(&before);
        let lit = Lit::new(&before, &[], SETTINGS.quality, &old);
        let shown = lit.relight(&after, &[], 2, |_| true).unwrap();
        let right = build(&after);
        let (_, wrong) = difference(&old, &right, &after);
        let (most, left) = difference(&shown, &right, &after);
        assert!(wrong > 0.05 && left < wrong / 8.0, "{left} of {wrong}");
        assert!(most < 0.1, "{most}");
        // Another model is another map.
        let mut other = after.clone();
        other.models[0].position.x += 0.1;
        assert!(lit.relight(&other, &[], 2, |_| true).is_err());
    }

    #[test]
    fn many_models_are_little_more_work() {
        let work = |count: i32| {
            let place =
                |i: i32| format!("model a at {} {} 0.5 scale 0.4\n", i % 10 - 5, i / 10 - 5);
            let models: String = (0..count).map(place).collect();
            let text = "sun direction 1 2 -4\nsky\nlight at 0 0 3 radius 12
                box min -6 -6 -1 max 6 6 0 texture floor
                box min -6 5 0 max 6 6 3 texture wall\n";
            let map = with_models(&(text.to_owned() + &models), ball(27));
            let level = Visibility::new(&map, &[]);
            let solver = Solver::new(&map, &[], &[], SETTINGS.quality, &level).unwrap();
            let mut workers = Workers {
                threads: 2,
                on_progress: &mut |_| true,
                done: 0.0,
                work: 0,
            };
            solver.solve(&mut workers).unwrap();
            workers.work
        };
        let (without, with) = (work(0), work(100));
        assert!(with < without * 10, "{with} instead of {without}");
    }

    #[test]
    fn a_moved_light_is_little_work() {
        let light = |i: i32| {
            format!(
                "light at {} {} 2.5 radius 8\n",
                i % 6 * 2 - 5,
                i / 6 * 3 - 4
            )
        };
        let many: String = (0..24).map(light).collect();
        let (before, after) = (map(&many), map(&many.replacen("2.5", "2", 1)));
        let level = build(&before);
        let lit = Lit::new(&before, &[], SETTINGS.quality, &level);
        let (_, moved) = lit.relight_with_work(&after, &[], 1, |_| true).unwrap();
        let solver = Solver::new(&after, &[], &[], SETTINGS.quality, &level.visibility).unwrap();
        let mut workers = Workers {
            threads: 1,
            on_progress: &mut |_| true,
            done: 0.0,
            work: 0,
        };
        solver.solve(&mut workers).unwrap();
        assert!(moved * 5 < workers.work, "{moved} of {}", workers.work);
    }

    #[test]
    fn only_lights_may_be_different() {
        let before = map("light at 3 0 2.5 radius 8");
        let lit = Lit::new(&before, &[], SETTINGS.quality, &build(&before));
        let refused =
            |map: &Map, surfaces: &[Surface]| lit.relight(map, surfaces, 1, |_| true).is_err();
        assert!(!refused(&map(""), &[]));
        assert!(refused(&map("box min 0 0 2 max 1 1 3 texture crate"), &[]));
        assert!(refused(&map("spawn at 4 4 0"), &[]));
        assert!(refused(&before, &[Surface::default()]));
        assert!(lit.relight(&map(""), &[], 1, |_| false).is_err());
    }
}
