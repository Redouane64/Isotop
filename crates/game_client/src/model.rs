// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows a single model, to look at it from all sides.

use crate::scene::{create_texture, transparency};
use assets::Model;
use glam::{Mat4, Vec3};
use render_api::*;

/// What is behind the model.
pub const BACKGROUND: [f32; 3] = [0.24, 0.27, 0.31];
const FOV_Y: f32 = 0.6;
/// Where the light comes from: above, and to the left of whoever looks at the
/// front, which is -Y as in Blender.
const LIGHT: Vec3 = Vec3::new(-0.4, -0.5, 0.77);
/// How many shades there are.
const SHADES: u32 = 256;

/// Hands a model to the renderer, in a simple light that stays the same wherever
/// the camera is.
pub fn draws(renderer: &mut dyn Renderer, model: &Model) -> Result<Vec<Draw>, RenderError> {
    let shades: Vec<u8> = (0..SHADES).flat_map(shade).collect();
    let lightmap = renderer.create_texture(&TextureData {
        width: SHADES,
        height: 1,
        rgba: &shades,
        wrap: Wrap::Clamp,
        has_smaller: false,
    })?;
    let textures = model.textures.iter();
    let textures = textures.map(|texture| create_texture(renderer, texture));
    let textures = textures.collect::<Result<Vec<_>, _>>()?;
    let meshes = model.meshes.iter().map(|mesh| {
        let vertices = mesh.points.iter().map(|point| {
            let towards = Vec3::from(point.normal).dot(LIGHT.normalize());
            // From the middle of the first pixel to that of the last.
            let shade = (towards + 1.0) / 2.0 * (SHADES - 1) as f32 + 0.5;
            Vertex {
                position: point.position,
                uv: point.uv,
                light_uv: [shade / SHADES as f32, 0.5],
            }
        });
        let vertices: Vec<_> = vertices.collect();
        let mesh_id = renderer.create_mesh(&MeshData {
            vertices: &vertices,
            indices: mesh.triangles.as_flattened(),
        })?;
        let texture = textures.get(mesh.texture as usize);
        Ok(Draw {
            mesh: mesh_id,
            material: Material::Lightmapped {
                albedo: *texture.ok_or(RenderError::InvalidData("a mesh without its texture"))?,
                lightmap,
                transparency: transparency(mesh.transparency),
                glow: 0.0,
                uv_scale: 1.0,
                uv_offset: [0.0; 2],
            },
            transform: Mat4::IDENTITY,
        })
    });
    meshes.collect()
}

/// A pixel of light, from what faces away from the light to what faces it. Not
/// black at the back, so that every side can be seen.
fn shade(index: u32) -> [u8; 4] {
    let towards = index as f32 / (SHADES - 1) as f32;
    let light = 0.3 + 0.8 * towards * towards;
    let byte = (light / MAX_LIGHT * 255.0).round() as u8;
    [byte, byte, byte, 255]
}

/// Looks in a direction from where the whole model is in the picture, if that is
/// at least as wide as high.
pub fn camera(model: &Model, yaw: f32, pitch: f32) -> Camera {
    let [min, max] = model.bounds().map(Vec3::from);
    // Even a flat or tiny one can't be nearer than the camera can see.
    let radius = ((max - min).length() / 2.0).max(0.001);
    let distance = radius / (FOV_Y / 2.0).sin() * 1.05;
    let mut camera = Camera {
        position: Vec3::ZERO,
        yaw,
        pitch,
        fov_y: FOV_Y,
        near: (distance - radius) / 2.0,
        far: distance + radius * 2.0,
    };
    let forward = -camera.view().row(2).truncate();
    camera.position = (min + max) / 2.0 - forward * distance;
    camera
}
