// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The colors and the glow of materials, wherever a game shows models.

use assets::{
    Animation, Asset, Assets, Embedded, Folder, Importer, Importers, Look, LookTrack, LookValues,
    Model, MovingLook,
};
use game_client::scene::{Figure, Scene};
use game_shared::gait::IDLE;
use glam::Vec3;
use isotope_game::MODULES;
use render_api::{Draw, Material, Target};
use std::path::Path;
use std::time::Duration;
use world::Item;

const RED: Look = Look {
    color: [1.0, 0.0, 0.0, 1.0],
    glow: [0.0; 3],
};

/// The default player, whose first material is red at rest and lights up within a
/// second.
fn player() -> Model {
    let files = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-files");
    let importers = modules::assemble(MODULES).unwrap().take().unwrap();
    let folder = Folder::open(Path::new(files)).unwrap();
    let assets = Assets::new(vec![Box::new(folder)], importers, None);
    let mut model = Model::clone(&assets.load("models/player.glb").get());
    let skeleton = model.skeleton.as_mut().unwrap();
    skeleton.looks = vec![MovingLook {
        material: "sign".into(),
        rest: RED,
    }];
    skeleton.animations.push(Animation {
        name: "light".into(),
        repeats: false,
        events: Vec::new(),
        tracks: Vec::new(),
        shapes: Vec::new(),
        looks: vec![LookTrack {
            look: 0,
            step: false,
            times: vec![0.0, 1.0],
            values: LookValues::Glow(vec![[0.0; 3], [1.0; 3]]),
        }],
    });
    model.meshes[0].moving_look = Some(0);
    model
}

/// A cube that always glows blue.
fn lamp() -> Model {
    let mut lamp = Model::placeholder();
    lamp.meshes[0].look.glow = [0.0, 0.0, 1.0];
    lamp
}

/// Each file says which model it is.
fn assets() -> Assets {
    let read = |file: &[u8]| match file {
        b"player" => Ok(player()),
        _ => Ok(lamp()),
    };
    let mut importers = Importers::default();
    let importer = Importer::new::<Model>("test", 1, &["glb"], read);
    importers.add(importer).unwrap();
    let files: &[(&str, &[u8])] = &[
        ("models/player.glb", b"player"),
        ("models/player.animations.toml", b"[actions.light]"),
        ("models/lamp.glb", b"lamp"),
    ];
    Assets::new(vec![Box::new(Embedded(files))], importers, None)
}

fn shown(draw: &Draw) -> ([f32; 4], Vec3) {
    match draw.material {
        Material::Model { color, glow, .. } => (color, glow),
        _ => panic!("{:?}", draw.material),
    }
}

#[test]
fn players_what_they_hold_and_what_maps_place_show_their_looks() {
    let assets = assets();
    let target = Target::Offscreen {
        width: 16,
        height: 16,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let yard = b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
model lamp at 3 0 0";
    let map = map_text::parse(yard).unwrap();
    let mut scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    let standing = Figure {
        position: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        ducked: false,
        animations: vec![IDLE],
        acting: Vec::new(),
        item: Some(Item::new("lamp").unwrap()),
        limp: None,
    };
    let action = scene.animations().action_number("light").unwrap();
    let lit = Figure {
        acting: vec![animations::Acting {
            action,
            seconds: 0.5,
            share: 1.0,
        }],
        ..standing.clone()
    };
    let figures = [standing, lit];
    scene
        .load_items(renderer.as_mut(), &assets, &figures)
        .unwrap();
    let meshes = player().meshes.len();
    let all = scene.draws(None, &[], &[], Duration::ZERO).len();
    let blue = ([1.0; 4], Vec3::Z);
    for (figure, glow) in figures.iter().zip([0.0, 0.5]) {
        let posed = scene.pose(std::slice::from_ref(figure), None);
        let draws = scene.draws(None, &posed, &[], Duration::ZERO);
        assert_eq!(draws.len(), all + meshes + 1);
        assert_eq!(shown(&draws[all - 1]), blue, "what the map places");
        // Brighter than half, because such values are not in proportion to light.
        let (color, now) = shown(&draws[all]);
        assert_eq!(color, RED.color);
        let expected = Vec3::splat(f32::powf(glow, 1.0 / 2.2));
        assert!(now.distance(expected) < 1e-3, "{now}");
        for other in &draws[all + 1..all + meshes] {
            assert_eq!(shown(other), ([1.0; 4], Vec3::ZERO));
        }
        assert_eq!(shown(&draws[all + meshes]), blue, "what a player holds");
    }
}
