// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

mod maps;

use glam::Vec3;
use map_api::{Brush, Face, Map};
use map_visibility::{Visibility, hides};
use maps::{Chance, KINDS};

fn glass(map: &Map) -> Vec<bool> {
    let is_glass = |name: &String| name.contains("glass") || name == "open-sky";
    map.textures.iter().map(is_glass).collect()
}

fn direction(chance: &mut Chance) -> Vec3 {
    loop {
        let p = chance.point(Vec3::NEG_ONE, Vec3::ONE);
        if (0.01..1.0).contains(&p.length()) {
            return p.normalize();
        }
    }
}

/// How far along a line a brush begins, and its face there.
fn hit(brush: &Brush, from: Vec3, direction: Vec3) -> Option<(f32, &Face)> {
    let (mut enter, mut leave, mut first) = (0.0, f32::MAX, None);
    for face in brush.faces() {
        let height = face.plane.normal.dot(from) - face.plane.distance;
        let slope = face.plane.normal.dot(direction);
        if slope < 0.0 {
            if -height / slope > enter {
                (enter, first) = (-height / slope, Some(face));
            }
        } else if slope > 0.0 {
            leave = leave.min(-height / slope);
        } else if height > 0.0 {
            return None;
        }
    }
    (enter < leave).then_some((enter, first?))
}

/// Looks along random lines, and checks that whatever they meet first counts as
/// visible. Returns the share of the areas that players see where they start.
fn look_around(map: &Map, chance: &mut Chance, eyes: usize, lines: usize) -> f64 {
    let see_through = glass(map);
    let (visibility, unseen) = Visibility::find(map, &see_through);
    let solid = map.brushes.iter().filter(|b| hides(b, &see_through));
    let solid: Vec<&Brush> = solid.collect();
    let bounds = || map.brushes.iter().map(Brush::bounds);
    let min = bounds().map(|b| b.0).reduce(Vec3::min).unwrap();
    let max = bounds().map(|b| b.1).reduce(Vec3::max).unwrap();
    let faces = solid.iter().flat_map(|b| b.faces());
    let corners: Vec<Vec3> = faces.flat_map(|f| f.corners()).copied().collect();
    let is_free = |p: Vec3| !solid.iter().any(|b| b.contains(p));
    let nearest = |from: Vec3, direction: Vec3| {
        let hits = solid.iter().filter_map(|b| hit(b, from, direction));
        hits.min_by(|a, b| a.0.total_cmp(&b.0))
    };
    for i in 0..eyes {
        let mut eye = chance.point(min, max);
        if !is_free(eye) {
            continue;
        }
        // Half of them close to something, such as the edge of a doorway.
        if i % 2 == 0 {
            let direction = direction(chance);
            if let Some((distance, _)) = nearest(eye, direction) {
                eye += direction * (distance - 0.02);
            }
            if !is_free(eye) {
                continue;
            }
        }
        if !unseen.is_inside(&visibility, eye) {
            continue;
        }
        let seen = visibility.seen(eye);
        for i in 0..lines {
            // Every second one just past a corner, where mistakes are likely.
            let corner = corners[chance.next() as usize % corners.len()];
            let aim = corner - eye + direction(chance) * chance.between(0.0, 0.1);
            let direction = match i % 2 == 0 && aim.length() > 0.2 {
                true => aim.normalize(),
                false => direction(chance),
            };
            let Some((distance, face)) = nearest(eye, direction) else {
                continue;
            };
            let place = eye + direction * distance;
            let areas = visibility.areas_of(face.corners());
            assert!(
                seen.is_none_or(|seen| seen.overlaps(&areas))
                    && visibility.sees_box(eye, place - 0.01, place + 0.01),
                "{place} is not visible from {eye}"
            );
            let (right, up) = face.plane.normal.any_orthonormal_pair();
            let corners = [right + up, up - right, -right - up, right - up];
            let corners = corners.map(|corner| place + corner * 0.01);
            let inside = corners.map(|corner| corner - face.plane.normal * 1e-3);
            // Gaps that are narrower than 2 mm count as closed.
            let above = corners.map(|corner| corner + face.plane.normal * 3e-3);
            assert!(
                inside.into_iter().any(is_free)
                    || !above.into_iter().all(is_free)
                    || !unseen.hides(&visibility, &corners, face.plane.normal),
                "{place} counts as unseen, but not from {eye}"
            );
        }
    }
    let from = |eye| {
        let seen = visibility.seen(eye);
        seen.map_or(visibility.areas(), |seen| seen.count())
    };
    let seen = map.spawns.iter().map(|s| from(s.position + Vec3::Z));
    seen.sum::<usize>() as f64 / (map.spawns.len() * visibility.areas()) as f64
}

/// `RAYS=1000 cargo test --release` looks a thousand times as often.
#[test]
fn nothing_visible_counts_as_hidden() {
    let more: u64 = std::env::var("RAYS").map_or(1, |n| n.parse().unwrap());
    for kind in KINDS {
        let mut shares = Vec::new();
        for seed in 0..5 * more {
            let map = maps::make(kind, seed);
            shares.push(look_around(&map, &mut Chance(seed + 1), 60, 60));
        }
        let mean = shares.iter().sum::<f64>() / shares.len() as f64;
        eprintln!("{kind}: players see {:.0}% of the areas", mean * 100.0);
    }
}

/// `MAP=../../examples/test-level/maps/start.map cargo test --release` looks around in a map
/// from a file, whose textures with these names can be seen through.
#[test]
fn nothing_visible_in_a_file_counts_as_hidden() {
    let Ok(file) = std::env::var("MAP") else {
        return;
    };
    let more: usize = std::env::var("RAYS").map_or(1, |n| n.parse().unwrap());
    let map = map_text::parse(&std::fs::read(file).unwrap()).unwrap();
    let share = look_around(&map, &mut Chance(1), 2000 * more, 60);
    eprintln!("players see {:.0}% of the areas", share * 100.0);
}
