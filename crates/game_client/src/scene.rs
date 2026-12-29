// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player sees: the map, and a stand-in figure for every other player.

use assets::{Asset, Assets, Handle, Texture};
use glam::{Mat4, Vec3};
use map_api::Map;
use physics_api::{DUCKED_HEIGHT, STANDING_HEIGHT};
use render_api::*;
use std::error::Error;

/// For all textures of a map together. A stranger's project could otherwise use
/// up the memory with small files that hold large pictures.
pub const MAX_TEXTURE_BYTES: usize = 512 * 1024 * 1024;
pub const TOO_MANY_TEXTURES: &str = "the textures of the map need more than 512 MiB of memory";

pub struct Scene {
    level: Vec<Draw>,
    figure: Vec<Draw>,
    files: Vec<TextureFile>,
}

/// A texture that can change while the game runs.
struct TextureFile {
    asset: Handle<Texture>,
    seen: u64,
    id: TextureId,
}

/// Another player, as shown on screen.
#[derive(Clone, Copy, Debug)]
pub struct Figure {
    pub position: Vec3,
    pub yaw: f32,
    pub ducked: bool,
}

/// The camera at someone's eyes.
pub fn camera(eye: Vec3, yaw: f32, pitch: f32) -> Camera {
    Camera {
        position: eye,
        yaw,
        pitch,
        fov_y: 1.2,
        near: 0.05,
        far: 2000.0,
    }
}

impl Scene {
    pub fn load(
        renderer: &mut dyn Renderer,
        map: &Map,
        assets: &Assets,
    ) -> Result<Self, Box<dyn Error>> {
        let mut textures = Vec::new();
        let mut files = Vec::new();
        let mut bytes = 0;
        for name in &map.textures {
            let file = content::texture_file(name);
            let no_file =
                assets.read(&file, Texture::MAX_FILE_BYTES) == Err(assets::Error::Missing);
            let own = content::texture(name).filter(|_| no_file);
            textures.push(match own {
                Some(texture) => create_texture(renderer, &texture)?,
                None => {
                    let asset = assets.load::<Texture>(&file);
                    let mut seen = 0;
                    let texture = asset.changed(&mut seen).unwrap_or_else(|| asset.get());
                    bytes += texture.rgba.len();
                    if bytes > MAX_TEXTURE_BYTES {
                        return Err(TOO_MANY_TEXTURES.into());
                    }
                    let id = create_texture(renderer, &texture)?;
                    files.push(TextureFile { asset, seen, id });
                    id
                }
            });
        }
        let built = map_build::build(map)?;
        let mut pages = Vec::new();
        for rgba in &built.pages {
            pages.push(renderer.create_texture(&TextureData {
                width: map_build::PAGE_SIZE,
                height: map_build::PAGE_SIZE,
                rgba,
                wrap: Wrap::Clamp,
            })?);
        }
        let mut level = Vec::new();
        for part in &built.parts {
            level.push(Draw {
                mesh: renderer.create_mesh(&MeshData {
                    vertices: &part.vertices,
                    indices: &part.indices,
                })?,
                material: Material::Lightmapped {
                    albedo: textures[part.texture],
                    lightmap: pages[part.page],
                },
                transform: Mat4::IDENTITY,
            });
        }
        tracing::info!(
            shapes = map.brushes.len(),
            lights = map.lights.len(),
            draws = level.len(),
            lightmaps = pages.len(),
            "map ready to draw"
        );
        Ok(Self {
            level,
            figure: figure(renderer)?,
            files,
        })
    }

    /// Shows the newest version of every texture.
    pub fn refresh(&mut self, renderer: &mut dyn Renderer) -> Result<(), RenderError> {
        for file in &mut self.files {
            let Some(new) = file.asset.changed(&mut file.seen) else {
                continue;
            };
            let new = create_texture(renderer, &new)?;
            let old = std::mem::replace(&mut file.id, new);
            for draw in &mut self.level {
                if let Material::Lightmapped { albedo, .. } = &mut draw.material
                    && *albedo == old
                {
                    *albedo = new;
                }
            }
            renderer.destroy_texture(old);
        }
        Ok(())
    }

    pub fn draws(&self, figures: &[Figure]) -> Vec<Draw> {
        let mut draws = self.level.clone();
        for f in figures {
            let squash = if f.ducked {
                DUCKED_HEIGHT / STANDING_HEIGHT
            } else {
                1.0
            };
            let place = Mat4::from_translation(f.position)
                * Mat4::from_rotation_z(f.yaw)
                * Mat4::from_scale(Vec3::new(1.0, 1.0, squash));
            draws.extend(self.figure.iter().map(|part| Draw {
                transform: place * part.transform,
                ..*part
            }));
        }
        draws
    }
}

fn create_texture(
    renderer: &mut dyn Renderer,
    texture: &Texture,
) -> Result<TextureId, RenderError> {
    renderer.create_texture(&TextureData {
        width: texture.width,
        height: texture.height,
        rgba: &texture.rgba,
        wrap: Wrap::Repeat,
    })
}

/// Legs, a body, a head and a visor that shows which way it looks.
fn figure(renderer: &mut dyn Renderer) -> Result<Vec<Draw>, RenderError> {
    let (vertices, indices) = cube();
    let mesh = renderer.create_mesh(&MeshData {
        vertices: &vertices,
        indices: &indices,
    })?;
    let mut parts = Vec::new();
    for (color, middle, size) in [
        ([58, 62, 74], [0.0, 0.0, 0.42], [0.3, 0.46, 0.84]),
        ([208, 112, 40], [0.0, 0.0, 1.14], [0.36, 0.62, 0.6]),
        ([196, 160, 128], [0.0, 0.0, 1.62], [0.3, 0.28, 0.32]),
        ([24, 40, 56], [0.14, 0.0, 1.66], [0.08, 0.24, 0.1]),
    ] {
        parts.push(Draw {
            mesh,
            material: Material::Unlit {
                albedo: shaded(renderer, color)?,
            },
            transform: Mat4::from_translation(middle.into()) * Mat4::from_scale(size.into()),
        });
    }
    Ok(parts)
}

/// Three shades of a color, for the sides that face different ways.
fn shaded(renderer: &mut dyn Renderer, color: [u32; 3]) -> Result<TextureId, RenderError> {
    let rgba: Vec<u8> = [55, 70, 85]
        .into_iter()
        .flat_map(|percent| {
            let [r, g, b] = color.map(|c| (c * percent / 100) as u8);
            [r, g, b, 255]
        })
        .collect();
    renderer.create_texture(&TextureData {
        width: 3,
        height: 1,
        rgba: &rgba,
        wrap: Wrap::Clamp,
    })
}

/// One metre wide around the origin, each side in the shade for its axis.
fn cube() -> (Vec<Vertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    for axis in 0..3 {
        for sign in [-0.5f32, 0.5] {
            let first = vertices.len() as u32;
            for (a, b) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                let mut position = [0.0; 3];
                position[axis] = sign;
                position[(axis + 1) % 3] = a;
                position[(axis + 2) % 3] = b;
                vertices.push(Vertex {
                    position,
                    uv: [(axis as f32 + 0.5) / 3.0, 0.5],
                    light_uv: [0.0; 2],
                });
            }
            let order = if sign > 0.0 {
                [0, 1, 2, 0, 2, 3]
            } else {
                [0, 2, 1, 0, 3, 2]
            };
            indices.extend(order.map(|i| first + i));
        }
    }
    (vertices, indices)
}
