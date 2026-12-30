// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What both samples show: a map in 3D, the list of its entities, and a form
//! with the properties of the chosen one.

use game_client::scene::{Scene, camera};
use glam::Vec3;
use map_api::Map;
use render_api::{Frame, Overlay, Renderer, Target};
use std::time::Duration;

pub const SIZE: [u32; 2] = [1280, 720];

pub struct Sample {
    pub renderer: Box<dyn Renderer>,
    pub map: Map,
    scene: Scene,
}

pub fn open() -> Sample {
    let map = map_text::parse(content::map("machines").unwrap()).unwrap();
    let [width, height] = SIZE;
    let mut renderer = (render_soft::BACKEND.create)(Target::Offscreen { width, height }).unwrap();
    let assets = content::Maps::default().assets(Default::default()).unwrap();
    let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    Sample {
        renderer,
        map,
        scene,
    }
}

impl Sample {
    pub fn save(&mut self, overlay: &Overlay, name: &str) {
        let draws = self.scene.draws(None, &[], &[], Duration::ZERO);
        let frame = Frame {
            camera: camera(Vec3::new(-6.0, -4.0, 3.0), 0.5, -0.1),
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &draws,
            overlay,
        };
        self.renderer.render(&frame).unwrap();
        let image = self.renderer.capture().unwrap();
        let file = std::fs::File::create(name).unwrap();
        let mut encoder = png::Encoder::new(file, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&image.rgba).unwrap();
    }
}
