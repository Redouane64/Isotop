// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The ready-made shapes of broken pieces: flat outlines with some thickness.
//! Those of glass are only as thick as paper, and have a texture of their own: most
//! of a pane is hard to see, but shards are bright along their edges.

use crate::pieces::{Kind, Piece};
use glam::{Vec2, Vec3, vec2};
use render_api::*;

/// How much of a texture a piece of size 1 shows. Pieces are a fraction of what
/// broke, and so is what they show.
const TEXTURE: f32 = 0.3;

/// Counter-clockwise and convex, about as large as a circle with a diameter of 1.
type Outline = &'static [Vec2];

/// For each of `Kind::ALL`.
const OUTLINES: [[Outline; 3]; 4] = [
    // Boards that broke across.
    [
        &[
            vec2(-0.85, -0.17),
            vec2(0.7, -0.17),
            vec2(0.9, 0.02),
            vec2(0.76, 0.17),
            vec2(-0.8, 0.17),
        ],
        &[
            vec2(-0.55, -0.2),
            vec2(0.6, -0.2),
            vec2(0.45, 0.2),
            vec2(-0.72, 0.2),
        ],
        &[vec2(-0.8, -0.07), vec2(0.85, -0.03), vec2(-0.65, 0.09)],
    ],
    [
        &[vec2(-0.5, -0.4), vec2(0.65, -0.25), vec2(-0.1, 0.6)],
        &[
            vec2(-0.6, -0.2),
            vec2(0.2, -0.45),
            vec2(0.55, 0.1),
            vec2(0.05, 0.5),
        ],
        &[vec2(-0.75, -0.1), vec2(0.8, -0.2), vec2(0.35, 0.25)],
    ],
    // Torn sheets.
    [
        &[
            vec2(-0.55, -0.4),
            vec2(0.5, -0.45),
            vec2(0.6, 0.2),
            vec2(0.1, 0.45),
            vec2(-0.5, 0.35),
        ],
        &[
            vec2(-0.65, -0.2),
            vec2(0.55, -0.28),
            vec2(0.7, 0.15),
            vec2(-0.5, 0.25),
        ],
        &[vec2(-0.4, -0.35), vec2(0.5, -0.2), vec2(-0.25, 0.45)],
    ],
    // Lumps.
    [
        &[
            vec2(-0.4, -0.3),
            vec2(0.15, -0.45),
            vec2(0.45, -0.05),
            vec2(0.25, 0.4),
            vec2(-0.3, 0.35),
        ],
        &[
            vec2(-0.45, -0.25),
            vec2(0.35, -0.35),
            vec2(0.4, 0.25),
            vec2(-0.2, 0.4),
        ],
        &[vec2(-0.35, -0.35), vec2(0.45, -0.15), vec2(-0.05, 0.45)],
    ],
];

pub(crate) struct Shapes {
    meshes: [[MeshId; 3]; 4],
    /// The texture of glass, to draw blended.
    pub shard: TextureId,
}

impl Shapes {
    pub fn meshes(&self) -> Vec<MeshId> {
        self.meshes.into_iter().flatten().collect()
    }

    pub fn new(renderer: &mut dyn Renderer) -> Result<Self, RenderError> {
        let mut ids = [[MeshId(0); 3]; 4];
        for ((kind, outlines), ids) in Kind::ALL.into_iter().zip(OUTLINES).zip(&mut ids) {
            for (outline, id) in outlines.into_iter().zip(ids) {
                let (vertices, indices) = match kind {
                    Kind::Glass => shard(outline),
                    _ => solid(outline, kind.thickness()),
                };
                *id = renderer.create_model_mesh(&ModelMeshData {
                    vertices: &vertices,
                    indices: &indices,
                    colors: &[],
                })?;
            }
        }
        // From the middle of a shard to its edge.
        let rows = 16;
        let rgba = (0..rows).flat_map(|row| {
            let alpha = if row < rows - 2 { 70 } else { 215 };
            [225, 238, 235, alpha]
        });
        let rgba: Vec<u8> = rgba.collect();
        let shard = renderer.create_texture(&TextureData {
            width: 1,
            height: rows,
            rgba: &rgba,
            wrap: Wrap::Clamp,
            has_smaller: false,
        })?;
        Ok(Self { meshes: ids, shard })
    }

    pub fn mesh(&self, piece: &Piece) -> MeshId {
        let variants = self.meshes[piece.kind() as usize];
        variants[piece.variant() % variants.len()]
    }
}

/// Two copies of an outline, back to back, whose texture goes from the middle to
/// the edge.
fn shard(outline: Outline) -> (Vec<ModelVertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let count = outline.len() as u32;
    for side in [1.0, -1.0] {
        let first = vertices.len() as u32;
        let corners = outline.iter().map(|corner| (*corner, 1.0));
        vertices.extend(
            std::iter::once((Vec2::ZERO, 0.0))
                .chain(corners)
                .map(|(at, v)| vertex(at.extend(0.0), Vec3::Z * side, [0.5, v])),
        );
        for i in 0..count {
            let (a, b) = (first + 1 + i, first + 1 + (i + 1) % count);
            indices.extend(if side > 0.0 {
                [first, a, b]
            } else {
                [first, b, a]
            });
        }
    }
    (vertices, indices)
}

fn vertex(position: Vec3, normal: Vec3, uv: [f32; 2]) -> ModelVertex {
    ModelVertex {
        position: position.to_array(),
        normal: normal.to_array(),
        uv,
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    }
}

/// Two copies of an outline with sides between them.
fn solid(outline: Outline, thickness: f32) -> (Vec<ModelVertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let mut add = |corners: &[Vec3]| {
        let first = vertices.len() as u32;
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        vertices.extend(corners.iter().map(|corner| {
            // The sides continue the picture of the top.
            let uv = [corner.x, corner.y + corner.z].map(|n| n * TEXTURE);
            vertex(*corner, normal.normalize(), uv)
        }));
        for i in 2..corners.len() as u32 {
            indices.extend([first, first + i - 1, first + i]);
        }
    };
    let at = |z: f32| outline.iter().map(move |corner| corner.extend(z));
    let top: Vec<Vec3> = at(thickness / 2.0).collect();
    let bottom: Vec<Vec3> = at(-thickness / 2.0).collect();
    add(&top);
    add(&bottom.iter().rev().copied().collect::<Vec<_>>());
    for i in 0..outline.len() {
        let next = (i + 1) % outline.len();
        add(&[bottom[i], bottom[next], top[next], top[i]]);
    }
    (vertices, indices)
}
