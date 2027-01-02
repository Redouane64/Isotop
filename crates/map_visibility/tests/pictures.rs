// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws maps with and without what is hidden. Both pictures have to be the
//! same, down to the last bit.

mod maps;

use assets::{Assets, Importers};
use game_client::scene::{Figure, Scene, camera};
use game_client::view::View;
use game_shared::gait::IDLE;
use glam::{Quat, Vec3};
use map_api::Brush;
use maps::{Chance, KINDS};
use physics_api::Pose;
use render_api::{Frame, Target};
use std::time::Duration;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;

/// Closer than the near plane reaches in the corners of a picture. A camera there
/// looks through the surface, and a player's eyes never get that close.
fn is_too_close(brush: &Brush, eye: Vec3) -> bool {
    let heights = brush.faces().iter().map(|f| f.plane);
    let heights = heights.map(|plane| plane.normal.dot(eye) - plane.distance);
    (0.0..0.1).contains(&heights.reduce(f32::max).unwrap())
}

/// `RAYS=100 cargo test --release` draws a hundred times as many.
#[test]
fn leaving_out_what_is_hidden_changes_no_picture() {
    let more: u64 = std::env::var("RAYS").map_or(1, |n| n.parse().unwrap());
    let target = Target::Offscreen {
        width: WIDTH,
        height: HEIGHT,
    };
    for kind in KINDS {
        let (mut drawn, mut all) = (0, 0);
        for seed in 0..2 * more {
            let map = maps::make(kind, seed);
            let mut renderer = (render_soft::BACKEND.create)(target.clone()).unwrap();
            let no_files = Assets::new(vec![], Importers::default(), None);
            let scene = Scene::load(renderer.as_mut(), &map, &no_files).unwrap();
            let mut chance = Chance(seed + 1);
            let figures: Vec<Figure> = (map.spawns.iter())
                .map(|spawn| Figure {
                    position: spawn.position,
                    yaw: chance.between(0.0, 6.0),
                    pitch: 0.0,
                    ducked: chance.one_in(2),
                    animations: vec![IDLE],
                    acting: Vec::new(),
                    item: None,
                    limp: None,
                })
                .collect();
            let bounds = || map.brushes.iter().map(|b| b.bounds());
            // Some of the eyes are outside of the map or inside a shape.
            let min = bounds().map(|b| b.0).reduce(Vec3::min).unwrap() - 1.0;
            let max = bounds().map(|b| b.1).reduce(Vec3::max).unwrap() + 1.0;
            for i in 0..40 {
                let eye = match map.spawns.get(i) {
                    Some(spawn) => spawn.position + Vec3::Z * 1.6,
                    None => chance.point(min, max),
                };
                if map.brushes.iter().any(|b| is_too_close(b, eye)) {
                    continue;
                }
                let camera = camera(eye, chance.between(0.0, 6.3), chance.between(-1.5, 1.5));
                let view = View::new(&camera, WIDTH as f32 / HEIGHT as f32);
                let reach = Vec3::new(12.0, 12.0, 4.0);
                // Moved, and turned around their middle as what players carry.
                let movers = (0..map.movers.len()).map(|mover| {
                    let (min, max) = map.mover_bounds(mover).unwrap();
                    let turn = Quat::from_rotation_z(chance.between(0.0, 6.3));
                    Pose::new(chance.point(-reach, reach), turn, (min + max) / 2.0).unwrap()
                });
                let movers: Vec<_> = movers.collect();
                let figures = scene.pose(&figures, None);
                let mut picture = |view| {
                    let draws = &scene.draws(view, &figures, &movers, Duration::ZERO);
                    let clear = [0.0; 3];
                    let frame = Frame {
                        camera,
                        area: None,
                        clear,
                        sky: None,
                        fog: scene.fog(eye),
                        draws,
                        sprites: &[],
                        overlay: &Default::default(),
                        lights: &[],
                    };
                    renderer.render(&frame).unwrap();
                    renderer.capture().unwrap().rgba
                };
                assert!(
                    picture(Some(&view)) == picture(None),
                    "something is missing in {kind} {seed} from {camera:?}"
                );
                let statistics = scene.statistics(&view, &movers);
                drawn += statistics.drawn_triangles;
                all += statistics.triangles;
            }
        }
        eprintln!("{kind}: {}% of the triangles drawn", drawn * 100 / all);
        // There is nothing behind walls in the clutter.
        assert!(kind == "clutter" || drawn < all * 3 / 4);
    }
}
