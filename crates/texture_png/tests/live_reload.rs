// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a running game does with a texture whose file changes. It knows only
//! the interfaces of the assets and the renderer.

use assets::{Assets, Folder, Handle, Importers, Texture};
use glam::{Mat4, Vec3};
use render_api::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A wall that fills the picture.
struct Game {
    renderer: Box<dyn Renderer>,
    wall: MeshId,
    asset: Handle<Texture>,
    seen: u64,
    texture: Option<TextureId>,
}

impl Game {
    fn new(asset: Handle<Texture>) -> Self {
        let target = Target::Offscreen {
            width: 16,
            height: 16,
        };
        let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
        let corner = |y: f32, z: f32| Vertex {
            position: [1.0, y * 9.0, z * 9.0],
            uv: [0.1; 2],
            light_uv: [0.0; 2],
            normal: [-1.0, 0.0, 0.0],
        };
        let wall = MeshData {
            vertices: &[
                corner(1.0, -1.0),
                corner(-1.0, -1.0),
                corner(-1.0, 1.0),
                corner(1.0, 1.0),
            ],
            indices: &[0, 1, 2, 0, 2, 3],
            pieces: &[],
        };
        Self {
            wall: renderer.create_mesh(&wall).unwrap(),
            renderer,
            asset,
            seen: 0,
            texture: None,
        }
    }

    /// Draws a frame and returns the color in the middle.
    fn frame(&mut self) -> [u8; 3] {
        if let Some(new) = self.asset.changed(&mut self.seen) {
            let data = TextureData {
                width: new.width,
                height: new.height,
                rgba: &new.rgba,
                wrap: Wrap::Repeat,
                has_smaller: true,
            };
            let new = self.renderer.create_texture(&data).unwrap();
            if let Some(old) = self.texture.replace(new) {
                self.renderer.destroy_texture(old);
            }
        }
        let wall = Draw {
            mesh: self.wall,
            material: Material::Unlit {
                albedo: self.texture.unwrap(),
            },
            transform: Mat4::IDENTITY,
            bones: &[],
            vertices: &[],
            lights: 0,
        };
        let frame = Frame {
            camera: Camera {
                position: Vec3::ZERO,
                yaw: 0.0,
                pitch: 0.0,
                fov_y: 1.0,
                near: 0.1,
                far: 10.0,
            },
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &[wall],
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        self.renderer.render(&frame).unwrap();
        let image = self.renderer.capture().unwrap();
        let middle = (8 * 16 + 8) * 4;
        image.rgba[middle..middle + 3].try_into().unwrap()
    }

    /// Plays until the wall has this color. Returns how long that took.
    fn play_until(&mut self, color: [u8; 3]) -> Duration {
        let start = Instant::now();
        while self.frame() != color {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
        start.elapsed()
    }
}

fn save(path: &Path, size: u32, color: [u8; 3]) {
    let mut encoder = png::Encoder::new(fs::File::create(path).unwrap(), size, size);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    let pixels = color.repeat((size * size) as usize);
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
}

#[test]
fn a_changed_texture_is_on_screen_within_a_second() {
    let project = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("live-reload");
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("textures")).unwrap();
    let file = project.join("textures/wall.png");
    save(&file, 4, [255, 0, 0]);

    let mut registry = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let importers = registry.take::<Importers>().unwrap();
    let folder = Folder::open(&project).unwrap();
    let mut assets = Assets::new(vec![Box::new(folder)], importers, None);
    assets.watch().unwrap();
    let mut game = Game::new(assets.load("textures/wall.png"));
    assert_eq!(game.frame(), [255, 0, 0]);

    // The largest picture is the slowest to load. A busy computer can delay
    // some of the changes, but not all of them.
    let mut times = Vec::new();
    while times.iter().all(|time| *time >= Duration::from_secs(1)) {
        assert!(times.len() < 5, "took {times:?}");
        let color = [0, 0, 255 - times.len() as u8];
        save(&file, Texture::MAX_SIZE, color);
        times.push(game.play_until(color));
    }

    // The placeholder's first square.
    fs::remove_file(&file).unwrap();
    game.play_until([255, 0, 255]);
}
