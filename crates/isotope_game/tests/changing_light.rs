// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The client mixes the light of a map again when lamps and doors change.

use game_client::loading::Contents;
use game_client::scene::{Scene, camera};
use glam::Vec3;
use map_build::{Layer, PAGE_SIZE, Patch, Quality, Settings};
use physics_api::Pose;
use render_api::*;
use std::time::Duration;

/// A dark floor under a lamp, with a door beside it and shallow water.
const MAP: &[u8] = b"isotope-map 1
ambient 60 60 60
spawn at 0 0 0
light at 0 0 3 brightness 2 radius 9 entity lamp
entity lamp name lamp
entity door name door
box min -4 -4 -0.5 max 4 4 0 texture a
box min 2 -1 0 max 2.2 1 2 texture a entity door shadow
water min -4 -4 0 max 4 4 0.5 texture a";

/// A scene whose lightmaps are black, but for two layers that fill them: one of the lamp,
/// and one that comes through the door.
fn scene(renderer: &mut dyn Renderer, layers: &[(Option<usize>, Option<usize>)]) -> Scene {
    let map = map_text::parse(MAP).unwrap();
    let assets = assets::Assets::new(vec![], Default::default(), None);
    let settings = Settings::new(Quality::Draft);
    let mut contents = Contents::load(&map, &assets, settings, |_| true).unwrap();
    let level = &mut contents.level;
    for pixel in level
        .pages
        .iter_mut()
        .flat_map(|page| page.as_chunks_mut::<4>().0)
    {
        *pixel = [0, 0, 0, 255];
    }
    let patch = |page| Patch {
        page,
        x: 0,
        y: 0,
        width: PAGE_SIZE,
        rgb: vec![100; (PAGE_SIZE * PAGE_SIZE * 3) as usize],
    };
    let layers = layers.iter().map(|&(lamp, blocker)| Layer {
        lamp,
        blocker,
        patches: (0..level.pages.len()).map(patch).collect(),
    });
    level.layers = layers.collect();
    Scene::new(renderer, contents).unwrap()
}

fn open() -> Box<dyn Renderer> {
    let target = Target::Offscreen {
        width: 64,
        height: 36,
    };
    (render_soft::BACKEND.create)(target).unwrap()
}

/// How bright the floor is.
fn brightness(renderer: &mut dyn Renderer, scene: &Scene) -> f64 {
    let frame = Frame {
        camera: camera(Vec3::new(0.0, 0.0, 3.0), 0.0, -1.5),
        area: None,
        clear: [0.0; 3],
        sky: None,
        fog: None,
        draws: &scene.draws(None, &[], &[Pose::GONE], Duration::ZERO),
        sprites: &[],
        overlay: &Overlay::default(),
        lights: &[],
    };
    renderer.render(&frame).unwrap();
    let image = renderer.capture().unwrap();
    let colors = image.rgba.as_chunks::<4>().0.iter();
    colors.map(|[r, ..]| f64::from(*r)).sum::<f64>() / f64::from(64 * 36)
}

#[test]
fn lamps_and_doors_change_the_light_of_the_map() {
    let mut renderer = open();
    let renderer = renderer.as_mut();
    let mut scene = scene(renderer, &[(Some(0), None), (None, Some(0))]);
    // The lamp is on and the door is closed when it is first shown.
    let lamp = brightness(renderer, &scene);
    assert!(lamp > 10.0, "{lamp}");
    let mut shown = |lamps: &[f32], movers: &[Pose]| {
        scene.set_light(renderer, lamps, movers).unwrap();
        brightness(renderer, &scene)
    };
    assert_eq!(shown(&[], &[]), lamp);
    assert!(shown(&[0.0], &[]) < 1.0);
    let half = shown(&[0.25], &[]);
    // Half as bright for eyes, because lightmaps hold the square root.
    assert!((half - lamp / 2.0).abs() < 2.0, "{half} {lamp}");
    assert_eq!(shown(&[0.0], &[Pose::GONE]), lamp);
    let open = Pose::from(Vec3::Z * 2.0);
    assert_eq!(shown(&[0.0], &[open]), lamp);
    assert!(shown(&[1.0], &[open]) > lamp * 1.3);
    assert_eq!(shown(&[1.0], &[Pose::HOME]), lamp);
}

/// What moved is as bright as its lightmap times its tint, so that both have to change.
#[test]
fn what_moved_and_water_follow_the_new_light() {
    let mut renderer = open();
    let renderer = renderer.as_mut();
    let mut scene = scene(renderer, &[(Some(0), None)]);
    let moved = [Pose::from(Vec3::NEG_X)];
    let tint = |scene: &Scene| {
        let draws = scene.draws(None, &[], &moved, Duration::ZERO);
        let materials = draws.iter().map(|draw| draw.material);
        let tints = materials.filter_map(|material| match material {
            Material::Lightmapped { tint, .. } if tint != Vec3::ONE => Some(tint.x),
            _ => None,
        });
        tints.reduce(f32::max).unwrap()
    };
    let fog = |scene: &Scene| scene.fog(Vec3::new(0.0, 0.0, 0.2)).unwrap().color[0];
    let (lit, lit_fog) = (tint(&scene), fog(&scene));
    scene.set_light(renderer, &[0.0], &moved).unwrap();
    assert!(tint(&scene) > lit, "{} {lit}", tint(&scene));
    assert!(fog(&scene) < lit_fog);
    scene.set_light(renderer, &[1.0], &moved).unwrap();
    assert_eq!((tint(&scene), fog(&scene)), (lit, lit_fog));
}
