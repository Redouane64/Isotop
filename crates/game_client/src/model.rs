// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows a single model, to look at it from all sides.

use crate::scene::{create_texture, transparency};
use assets::{Look, Mesh, Model, Point, Skeleton, Skin};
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
    shaped_meshes(&model.meshes, model.skeleton.as_ref(), shapes)
}

/// The same for other meshes with the skeleton of a model, such as a lighter version.
pub(crate) fn shaped_meshes(
    meshes: &[Mesh],
    skeleton: Option<&Skeleton>,
    shapes: &[f32],
) -> Vec<Vec<ModelVertex>> {
    let rest = skeleton.iter().flat_map(|skeleton| &skeleton.shapes);
    let differs: Vec<_> = rest.zip(shapes).map(|(s, now)| s.rest != *now).collect();
    let meshes = meshes.iter().map(|mesh| {
        let mut offsets = mesh.shapes.iter().zip(&differs);
        match offsets.any(|(offsets, differs)| *differs && !offsets.is_empty()) {
            true => vertices(mesh, &mesh.shaped(shapes)),
            false => Vec::new(),
        }
    });
    meshes.collect()
}

/// The color and the glow that `Material::Model` needs. Textures have such values,
/// which are not in proportion to light.
fn display(look: Look) -> ([f32; 4], Vec3) {
    let curve = |n: f32| libm::powf(n, 1.0 / 2.2);
    let [r, g, b, alpha] = look.color;
    let color = [curve(r), curve(g), curve(b), alpha];
    (color, look.glow.map(curve).into())
}

/// Changes the material of a mesh to what it is now. `looks` are from `Pose::looks`.
/// One whose look never moves stays as `draws` made it.
pub fn show_look(material: &mut Material, mesh: &Mesh, looks: &[Look]) {
    if mesh.moving_look.is_none() {
        return;
    }
    if let Material::Model { color, glow, .. } = material {
        (*color, *glow) = display(mesh.shown_look(looks));
    }
}

/// Hands a model to the renderer, in a simple light that stays the same wherever
/// the camera is. `bones` are from `still` or `Skeleton::matrices`. To show it
/// again with others or somewhere else, change them in what this returns. Its shapes
/// and looks are those at rest, unless `vertices` are from `shaped`, and `show_look`
/// changes the materials, which are in the order of the meshes.
pub fn draws<'a>(
    renderer: &mut dyn Renderer,
    model: &Model,
    bones: &'a [Mat4],
) -> Result<Vec<Draw<'a>>, RenderError> {
    let textures = textures(renderer, model)?;
    let skeleton = model.skeleton.as_ref();
    mesh_draws(renderer, &model.meshes, &textures, skeleton, bones)
}

/// Hands only the textures of a model to the renderer.
pub(crate) fn textures(
    renderer: &mut dyn Renderer,
    model: &Model,
) -> Result<Vec<TextureId>, RenderError> {
    let textures = model.textures.iter();
    let textures = textures.map(|texture| create_texture(renderer, texture));
    textures.collect()
}

/// The same as `draws`, for meshes with the skeleton and the textures of a model that the
/// renderer has already.
pub(crate) fn mesh_draws<'a>(
    renderer: &mut dyn Renderer,
    meshes: &[Mesh],
    textures: &[TextureId],
    skeleton: Option<&Skeleton>,
    bones: &'a [Mat4],
) -> Result<Vec<Draw<'a>>, RenderError> {
    let light = ModelLight {
        towards: LIGHT.normalize(),
        // Bright at the back too, so that the colors of every side can be judged.
        shadow: Vec3::splat(0.65),
        direct: Vec3::splat(0.45),
    };
    let shapes = skeleton.map_or_else(Vec::new, |skeleton| skeleton.resting_shapes());
    let looks = skeleton.map_or_else(Vec::new, |skeleton| skeleton.resting_looks());
    let meshes = meshes.iter().map(|mesh| {
        let vertices = vertices(mesh, &mesh.shaped(&shapes));
        let mesh_id = renderer.create_model_mesh(&ModelMeshData {
            vertices: &vertices,
            colors: &mesh.colors,
            indices: mesh.triangles.as_flattened(),
        })?;
        let texture = |index: u32| {
            let texture = textures.get(index as usize).copied();
            texture.ok_or(RenderError::InvalidData("a mesh without its texture"))
        };
        let (color, glow) = display(mesh.shown_look(&looks));
        Ok(Draw {
            mesh: mesh_id,
            material: Material::Model {
                albedo: texture(mesh.texture)?,
                color,
                glow,
                glow_map: mesh.glow_texture.map(texture).transpose()?,
                both_sides: mesh.both_sides,
                transparency: transparency(mesh.transparency),
                light,
            },
            transform: Mat4::IDENTITY,
            bones,
            vertices: &[],
            lights: 0,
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
