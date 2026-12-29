// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The default player, `examples/test-level/models/player.glb`.

use assets::{Animation, Importers, Model};
use glam::Vec3;
use physics_api::{DUCKED_HEIGHT, STANDING_HEIGHT};

const FILE: &[u8] = include_bytes!("../../../examples/test-level/models/player.glb");
const FRAME: f32 = 1.0 / 30.0;

fn player() -> Model {
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let importers: Importers = modules.take().unwrap();
    model_gltf::import(FILE, &importers).unwrap()
}

fn animation<'a>(model: &'a Model, name: &str) -> &'a Animation {
    let mut all = model.skeleton.iter().flat_map(|s| &s.animations);
    all.find(|a| a.name == name).expect(name)
}

fn points(model: &Model, animation: &Animation, seconds: f32) -> Vec<Vec3> {
    let skeleton = model.skeleton.as_ref().unwrap();
    let bones = skeleton.matrices(Some(animation), seconds);
    let bent = model.meshes.iter().flat_map(|mesh| mesh.bent(&bones));
    bent.map(|point| point.position.into()).collect()
}

fn frames(animation: &Animation) -> impl Iterator<Item = f32> + use<> {
    let count = (animation.seconds() / FRAME).round() as usize;
    (0..=count).map(|frame| frame as f32 * FRAME)
}

#[test]
fn the_player_stays_within_the_limits_of_a_character() {
    let model = player();
    let triangles: usize = model.meshes.iter().map(|m| m.triangles.len()).sum();
    assert!(triangles <= 5000, "{triangles}");
    assert!(model.skeleton.as_ref().unwrap().bones.len() <= 64);
    assert_eq!(model.textures.len(), 1);
    let texture = &model.textures[0];
    assert!(texture.width <= 1024 && texture.height <= 1024);
}

#[test]
fn the_player_fits_the_height_of_its_box_and_stays_above_the_ground() {
    let model = player();
    for (name, height) in [
        ("idle", STANDING_HEIGHT),
        ("walk", STANDING_HEIGHT),
        ("run", STANDING_HEIGHT),
        ("jump", STANDING_HEIGHT),
        ("climb", STANDING_HEIGHT),
        ("death", STANDING_HEIGHT),
        ("crouch_idle", DUCKED_HEIGHT),
        ("crouch_walk", DUCKED_HEIGHT),
    ] {
        let animation = animation(&model, name);
        for seconds in frames(animation) {
            for point in points(&model, animation, seconds) {
                assert!(point.z < height, "{name} at {seconds}: {point}");
                assert!(point.z > -0.025, "{name} at {seconds}: {point}");
            }
        }
    }
}

#[test]
fn repeating_animations_end_as_they_start() {
    let model = player();
    for name in ["idle", "walk", "run", "crouch_idle", "crouch_walk", "climb"] {
        let animation = animation(&model, name);
        let start = points(&model, animation, 0.0);
        let end = points(&model, animation, animation.seconds());
        for (a, b) in start.iter().zip(end) {
            assert!(a.distance(b) < 1e-3, "{name}: {a} and {b}");
        }
    }
}

/// At the speeds that docs/models.md gives, what touches the ground stays there.
#[test]
fn feet_do_not_slide() {
    let model = player();
    for (name, speed) in [("walk", 1.33), ("run", 8.13), ("crouch_walk", 2.71)] {
        let animation = animation(&model, name);
        let times: Vec<f32> = frames(animation).collect();
        let mut touching = 0;
        for pair in times.windows(2) {
            let before = points(&model, animation, pair[0]);
            let after = points(&model, animation, pair[1]);
            for (a, b) in before.iter().zip(after) {
                if a.z < 0.003 && b.z < 0.003 {
                    let slid = b.y - a.y - speed * FRAME;
                    assert!(slid.abs() < 0.005, "{name} at {}: {slid} m", pair[0]);
                    touching += 1;
                }
            }
        }
        assert!(touching > 10, "{name}");
    }
}
