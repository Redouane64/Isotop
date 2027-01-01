// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows a single model, to look at it from all sides.

use crate::scene::{create_texture, transparency};
use assets::{Mesh, Model, Point, Skin};
use glam::{Mat4, Vec3};
use render_api::*;

/// What is behind the model.
pub const BACKGROUND: [f32; 3] = [0.24, 0.27, 0.31];
const FOV_Y: f32 = 0.6;
/// Where the light comes from: above, and to the left of whoever looks at the
/// front, which is -Y as in Blender.
const LIGHT: Vec3 = Vec3::new(-0.4, -0.5, 0.77);

/// The bones of a model that nothing moves. One without a skeleton has one as
/// well, because renderers need it.
pub fn still(model: &Model) -> Vec<Mat4> {
    let bones = model.skeleton.as_ref().map_or(1, |s| s.bones.len());
    vec![Mat4::IDENTITY; bones]
}

fn vertices(mesh: &Mesh, points: &[Point]) -> Vec<ModelVertex> {
    // The list is empty without a skeleton.
    let skins = mesh.skins.iter().copied();
    let skins = skins.chain(std::iter::repeat(Skin::one(0)));
    let vertices = points.iter().zip(skins);
    let vertices = vertices.map(|(point, skin)| ModelVertex {
        position: point.position,
        normal: point.normal,
        uv: point.uv,
        bones: skin.bones,
        weights: skin.weights,
    });
    vertices.collect()
}

/// For each mesh, what `Draw::vertices` needs while its shapes show this much, from
/// `Pose::shapes`. Those that look as at rest have none.
pub fn shaped(model: &Model, shapes: &[f32]) -> Vec<Vec<ModelVertex>> {
    let rest = model.skeleton.iter().flat_map(|skeleton| &skeleton.shapes);
    let differs: Vec<_> = rest.zip(shapes).map(|(s, now)| s.rest != *now).collect();
    let meshes = model.meshes.iter().map(|mesh| {
        let mut offsets = mesh.shapes.iter().zip(&differs);
        match offsets.any(|(offsets, differs)| *differs && !offsets.is_empty()) {
            true => vertices(mesh, &mesh.shaped(shapes)),
            false => Vec::new(),
        }
    });
    meshes.collect()
}

/// Hands a model to the renderer, in a simple light that stays the same wherever
/// the camera is. `bones` are from `still` or `Skeleton::matrices`. To show it
/// again with others or somewhere else, change them in what this returns. Its shapes
/// show as much as at rest, unless `vertices` are those from `shaped`.
pub fn draws<'a>(
    renderer: &mut dyn Renderer,
    model: &Model,
    bones: &'a [Mat4],
) -> Result<Vec<Draw<'a>>, RenderError> {
    let light = ModelLight {
        towards: LIGHT.normalize(),
        // Not black at the back, so that every side can be seen.
        shadow: Vec3::splat(0.3),
        direct: Vec3::splat(0.8),
    };
    let textures = model.textures.iter();
    let textures = textures.map(|texture| create_texture(renderer, texture));
    let textures = textures.collect::<Result<Vec<_>, _>>()?;
    let skeleton = model.skeleton.as_ref();
    let shapes = skeleton.map_or_else(Vec::new, |skeleton| skeleton.resting_shapes());
    let meshes = model.meshes.iter().map(|mesh| {
        let vertices = vertices(mesh, &mesh.shaped(&shapes));
        let mesh_id = renderer.create_model_mesh(&ModelMeshData {
            vertices: &vertices,
            indices: mesh.triangles.as_flattened(),
        })?;
        let texture = textures.get(mesh.texture as usize);
        Ok(Draw {
            mesh: mesh_id,
            material: Material::Model {
                albedo: *texture.ok_or(RenderError::InvalidData("a mesh without its texture"))?,
                transparency: transparency(mesh.transparency),
                light,
            },
            transform: Mat4::IDENTITY,
            bones,
            vertices: &[],
        })
    });
    meshes.collect()
}

/// The same model somewhere else and in another light.
pub(crate) fn placed<'a>(
    draws: &[Draw<'static>],
    transform: Mat4,
    light: ModelLight,
) -> impl Iterator<Item = Draw<'a>> {
    draws.iter().map(move |part| {
        let mut material = part.material;
        if let Material::Model { light: old, .. } = &mut material {
            *old = light;
        }
        Draw {
            material,
            transform,
            ..*part
        }
    })
}

/// Looks in a direction from where the whole model is in the picture, if that is
/// at least as wide as high.
pub fn camera(model: &Model, yaw: f32, pitch: f32) -> Camera {
    camera_around(model.bounds(), yaw, pitch)
}

/// The same for whatever is in a box with these corners.
pub fn camera_around(corners: [[f32; 3]; 2], yaw: f32, pitch: f32) -> Camera {
    let [min, max] = corners.map(Vec3::from);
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
