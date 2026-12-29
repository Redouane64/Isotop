// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player sees: the map, and a stand-in figure for every other player.

use crate::loading::{Contents, Picture};
use assets::{Assets, Handle, Texture};
use glam::{Mat4, Vec3};
use map_api::Map;
use physics_api::{DUCKED_HEIGHT, STANDING_HEIGHT};
use render_api::*;
use std::error::Error;

pub struct Scene {
    /// With the position in `Map::movers` of those that move.
    level: Vec<(Option<usize>, Draw)>,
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
    /// Takes as long as the map needs, and stops everything else meanwhile.
    pub fn load(
        renderer: &mut dyn Renderer,
        map: &Map,
        assets: &Assets,
    ) -> Result<Self, Box<dyn Error>> {
        let contents = Contents::load(map, assets, |_| true)?;
        Ok(Self::new(renderer, contents)?)
    }

    /// Hands everything to the renderer.
    pub fn new(renderer: &mut dyn Renderer, contents: Contents) -> Result<Self, RenderError> {
        let Contents {
            textures: pictures,
            level: built,
        } = contents;
        let mut textures = Vec::new();
        let mut files = Vec::new();
        for Picture { texture, file } in pictures {
            let id = create_texture(renderer, &texture)?;
            textures.push(id);
            files.extend(file.map(|(asset, seen)| TextureFile { asset, seen, id }));
        }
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
            let draw = Draw {
                mesh: renderer.create_mesh(&MeshData {
                    vertices: &part.vertices,
                    indices: &part.indices,
                })?,
                material: Material::Lightmapped {
                    albedo: textures[part.texture],
                    lightmap: pages[part.page],
                },
                transform: Mat4::IDENTITY,
            };
            level.push((part.mover, draw));
        }
        tracing::info!(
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
            for (_, draw) in &mut self.level {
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

    /// `movers` are distances from where the map puts them. They are there if the
    /// list ends early.
    pub fn draws(&self, figures: &[Figure], movers: &[Vec3]) -> Vec<Draw> {
        let place = |mover: Option<usize>| mover.and_then(|mover| movers.get(mover));
        let moved = |(mover, draw): &(Option<usize>, Draw)| Draw {
            transform: Mat4::from_translation(place(*mover).copied().unwrap_or_default()),
            ..*draw
        };
        let mut draws: Vec<Draw> = self.level.iter().map(moved).collect();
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

/// Shows how much of a map is prepared.
pub struct ProgressBar {
    back: Draw,
    front: Draw,
}

impl ProgressBar {
    pub fn new(renderer: &mut dyn Renderer) -> Result<Self, RenderError> {
        let mesh = create_cube(renderer)?;
        let mut part = |color| -> Result<Draw, RenderError> {
            let albedo = shaded(renderer, color)?;
            Ok(Draw {
                mesh,
                material: Material::Unlit { albedo },
                transform: Mat4::IDENTITY,
            })
        };
        Ok(Self {
            back: part([70, 70, 70])?,
            front: part([255, 180, 60])?,
        })
    }

    /// For a camera at the origin that looks along +X. `share` is from 0 to 1.
    pub fn draws(&self, share: f32) -> [Draw; 2] {
        const WIDTH: f32 = 0.6;
        // The left end stays where it is.
        let middle = Vec3::new(0.95, WIDTH * (1.0 - share) / 2.0, 0.0);
        // Without any size it could not be drawn.
        let size = Vec3::new(0.01, WIDTH * share.max(0.001), 0.03);
        [
            Draw {
                transform: Mat4::from_translation(Vec3::X)
                    * Mat4::from_scale(Vec3::new(0.01, WIDTH, 0.03)),
                ..self.back
            },
            Draw {
                transform: Mat4::from_translation(middle) * Mat4::from_scale(size),
                ..self.front
            },
        ]
    }
}

/// Legs, a body, a head and a visor that shows which way it looks.
fn figure(renderer: &mut dyn Renderer) -> Result<Vec<Draw>, RenderError> {
    let mesh = create_cube(renderer)?;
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
fn create_cube(renderer: &mut dyn Renderer) -> Result<MeshId, RenderError> {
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
    renderer.create_mesh(&MeshData {
        vertices: &vertices,
        indices: &indices,
    })
}
