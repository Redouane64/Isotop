// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A stand-in for the game: one lit room with a crate in it. It depends on
//! `render_api` only, so it cannot tell which renderer is drawing it.

use glam::{Mat4, Vec3};
use render_api::*;

pub struct Room {
    draws: Vec<Draw>,
}

/// An axis-aligned box. `inward` faces the walls into the room.
fn box_mesh(size: Vec3, inward: bool, tile: f32) -> (Vec<Vertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            // u x v = +axis, so the corners run counter-clockwise seen from +axis.
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let base = vertices.len() as u32;
            for (a, b) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                let mut p = [0.0; 3];
                p[axis] = sign * size[axis] / 2.0;
                p[u] = (a - 0.5) * size[u];
                p[v] = (b - 0.5) * size[v];
                vertices.push(Vertex {
                    position: p,
                    // Keep textures upright on every wall.
                    uv: if axis == 1 {
                        [b * size[v] / tile, a * size[u] / tile]
                    } else {
                        [a * size[u] / tile, b * size[v] / tile]
                    },
                    light_uv: [a, b],
                });
            }
            let order = if (sign > 0.0) != inward {
                [0, 1, 2, 0, 2, 3]
            } else {
                [0, 2, 1, 0, 3, 2]
            };
            indices.extend(order.map(|i| base + i));
        }
    }
    (vertices, indices)
}

fn texture(
    renderer: &mut dyn Renderer,
    size: u32,
    wrap: Wrap,
    color: impl Fn(u32, u32) -> [u8; 3],
) -> Result<TextureId, RenderError> {
    let rgba: Vec<u8> = (0..size * size)
        .flat_map(|i| {
            let [r, g, b] = color(i % size, i / size);
            [r, g, b, 255]
        })
        .collect();
    renderer.create_texture(&TextureData {
        width: size,
        height: size,
        rgba: &rgba,
        wrap,
    })
}

impl Room {
    pub fn load(renderer: &mut dyn Renderer) -> Result<Self, RenderError> {
        let bricks = texture(renderer, 64, Wrap::Repeat, |x, y| {
            let shifted = if (y / 16) % 2 == 0 { x } else { x + 16 };
            if y % 16 < 2 || shifted % 32 < 2 {
                [92, 88, 82]
            } else {
                [150, 104 + (y % 16) as u8, 78]
            }
        })?;
        let planks = texture(renderer, 32, Wrap::Repeat, |x, y| {
            let border = x < 3 || y < 3 || x > 28 || y > 28 || x.abs_diff(y) < 2;
            if border {
                [120, 82, 40]
            } else {
                [186, 140, 78]
            }
        })?;
        // Stands in for the lightmap the map compiler will bake.
        let light = texture(renderer, 16, Wrap::Clamp, |x, y| {
            let d = ((x as f32 - 7.5).powi(2) + (y as f32 - 7.5).powi(2)).sqrt() / 10.6;
            let l = 255.0 * (1.0 - 0.8 * d);
            [l as u8, (l * 0.94) as u8, (l * 0.8) as u8]
        })?;
        let (vertices, indices) = box_mesh(Vec3::new(10.0, 8.0, 4.0), true, 2.0);
        let walls = renderer.create_mesh(&MeshData {
            vertices: &vertices,
            indices: &indices,
        })?;
        let (vertices, indices) = box_mesh(Vec3::splat(1.2), false, 1.2);
        let cube = renderer.create_mesh(&MeshData {
            vertices: &vertices,
            indices: &indices,
        })?;
        Ok(Self {
            draws: vec![
                Draw {
                    mesh: walls,
                    material: Material::Lightmapped {
                        albedo: bricks,
                        lightmap: light,
                    },
                    transform: Mat4::from_translation(Vec3::Z * 2.0),
                },
                Draw {
                    mesh: cube,
                    material: Material::Unlit { albedo: planks },
                    transform: Mat4::from_translation(Vec3::new(1.0, 0.8, 0.6))
                        * Mat4::from_rotation_z(0.5),
                },
            ],
        })
    }

    pub fn frame(&self) -> Frame<'_> {
        Frame {
            camera: Camera {
                position: Vec3::new(-4.0, -2.6, 1.7),
                yaw: 0.5,
                pitch: -0.08,
                fov_y: 1.2,
                near: 0.1,
                far: 100.0,
            },
            clear: [0.0, 0.0, 0.0],
            draws: &self.draws,
        }
    }
}
