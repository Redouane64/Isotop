// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player sees: the map, and a stand-in figure for every other player.

use crate::loading::{Contents, Surface};
use assets::{Assets, Texture};
use glam::{Mat4, Vec3};
use map_api::Map;
use map_build::Part;
use physics_api::{DUCKED_HEIGHT, STANDING_HEIGHT};
use render_api::*;
use std::error::Error;
use std::time::Duration;

pub struct Scene {
    surfaces: Vec<(Surface, TextureId)>,
    parts: Vec<ShownPart>,
    figure: Vec<Draw>,
}

struct ShownPart {
    /// Kept because a material that changes can need other meshes.
    part: Part,
    lightmap: TextureId,
    meshes: Vec<MeshId>,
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
        let Contents { surfaces, level } = contents;
        let mut shown = Vec::new();
        for surface in surfaces {
            let id = create_texture(renderer, surface.texture.get())?;
            shown.push((surface, id));
        }
        let mut pages = Vec::new();
        for rgba in &level.pages {
            pages.push(renderer.create_texture(&TextureData {
                width: map_build::PAGE_SIZE,
                height: map_build::PAGE_SIZE,
                rgba,
                wrap: Wrap::Clamp,
                has_smaller: false,
            })?);
        }
        let mut parts = Vec::new();
        for part in level.parts {
            let (surface, _) = &shown[part.texture];
            parts.push(ShownPart {
                meshes: create_meshes(renderer, &part, transparency(surface))?,
                lightmap: pages[part.page],
                part,
            });
        }
        tracing::info!(
            meshes = parts.iter().map(|p| p.meshes.len()).sum::<usize>(),
            lightmaps = pages.len(),
            "map ready to draw"
        );
        Ok(Self {
            surfaces: shown,
            parts,
            figure: figure(renderer)?,
        })
    }

    /// Shows the newest version of every material and texture. The light stays
    /// as it was when the map was opened.
    pub fn refresh(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
    ) -> Result<(), RenderError> {
        for (index, (surface, id)) in self.surfaces.iter_mut().enumerate() {
            let old = surface.material.get().clone();
            let mut is_new_texture = false;
            if surface.material.refresh() {
                let new = surface.material.get();
                if new.texture != old.texture {
                    // This frame waits for a picture that nothing else uses.
                    surface.texture = content::texture(assets, new);
                    is_new_texture = true;
                }
                if new.transparency != old.transparency {
                    for shown in self.parts.iter_mut().filter(|s| s.part.texture == index) {
                        let new = create_meshes(renderer, &shown.part, transparency(surface))?;
                        for old in std::mem::replace(&mut shown.meshes, new) {
                            renderer.destroy_mesh(old);
                        }
                    }
                }
            }
            if surface.texture.refresh() || is_new_texture {
                let new = create_texture(renderer, surface.texture.get())?;
                renderer.destroy_texture(std::mem::replace(id, new));
            }
        }
        Ok(())
    }

    /// What a surface of the map is made of, such as `metal`, for sounds and
    /// effects. `texture` is its position in `Map::textures`, as in
    /// `physics_api::Touched`.
    pub fn made_of(&self, texture: usize) -> Option<&str> {
        let (surface, _) = self.surfaces.get(texture)?;
        surface.material.get().surface.as_deref()
    }

    /// `movers` are distances from where the map puts them. They are there if the
    /// list ends early. `time` is how long textures have been scrolling, from any
    /// start.
    pub fn draws(&self, figures: &[Figure], movers: &[Vec3], time: Duration) -> Vec<Draw> {
        let mut draws = Vec::new();
        for shown in &self.parts {
            let (surface, albedo) = &self.surfaces[shown.part.texture];
            let look = surface.material.get();
            // The rest of whole pictures is enough, and stays exact for days.
            let offset = |speed: f32| -(time.as_secs_f64() * f64::from(speed)).fract() as f32;
            let material = Material::Lightmapped {
                albedo: *albedo,
                lightmap: shown.lightmap,
                transparency: transparency(surface),
                glow: look.glow,
                uv_scale: 1.0 / look.scale,
                uv_offset: look.scroll.map(offset),
            };
            let place = shown.part.mover.and_then(|mover| movers.get(mover));
            let transform = Mat4::from_translation(place.copied().unwrap_or_default());
            draws.extend(shown.meshes.iter().map(|&mesh| Draw {
                mesh,
                material,
                transform,
            }));
        }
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

fn transparency(surface: &Surface) -> Transparency {
    match surface.material.get().transparency {
        assets::Transparency::None => Transparency::None,
        assets::Transparency::CutOut => Transparency::CutOut,
        assets::Transparency::Blended => Transparency::Blended,
    }
}

/// One mesh, or one for each face if it is blended, because renderers sort
/// blended meshes by distance.
fn create_meshes(
    renderer: &mut dyn Renderer,
    part: &Part,
    transparency: Transparency,
) -> Result<Vec<MeshId>, RenderError> {
    let mut create = |vertices: &[Vertex], indices: &[u32]| {
        renderer.create_mesh(&MeshData { vertices, indices })
    };
    if transparency != Transparency::Blended {
        return Ok(vec![create(&part.vertices, &part.indices)?]);
    }
    // All triangles of a face start at the same corner.
    let faces = part
        .indices
        .as_chunks::<3>()
        .0
        .chunk_by(|a, b| a[0] == b[0]);
    faces
        .map(|triangles| {
            let corners = triangles.as_flattened().iter();
            let vertices: Vec<_> = corners.map(|&i| part.vertices[i as usize]).collect();
            let indices: Vec<_> = (0..vertices.len() as u32).collect();
            create(&vertices, &indices)
        })
        .collect()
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
        has_smaller: true,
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
        has_smaller: false,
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
