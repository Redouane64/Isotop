// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The ready-made shapes of broken pieces: flat outlines with some thickness.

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

pub(crate) struct Shapes([[MeshId; 3]; 4]);

impl Shapes {
    pub fn new(renderer: &mut dyn Renderer) -> Result<Self, RenderError> {
        let mut ids = [[MeshId(0); 3]; 4];
        for ((kind, outlines), ids) in Kind::ALL.into_iter().zip(OUTLINES).zip(&mut ids) {
            for (outline, id) in outlines.into_iter().zip(ids) {
                let (vertices, indices) = solid(outline, kind.thickness());
                *id = renderer.create_model_mesh(&ModelMeshData {
                    vertices: &vertices,
                    indices: &indices,
                })?;
            }
        }
        Ok(Self(ids))
    }

    pub fn mesh(&self, piece: &Piece) -> MeshId {
        let variants = self.0[piece.kind() as usize];
        variants[piece.variant() % variants.len()]
    }
}

/// Two copies of an outline, back to back, with sides between them if it is thick.
fn solid(outline: Outline, thickness: f32) -> (Vec<ModelVertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let mut add = |corners: &[Vec3]| {
        let first = vertices.len() as u32;
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        vertices.extend(corners.iter().map(|corner| ModelVertex {
            position: corner.to_array(),
            normal: normal.normalize().to_array(),
            // The sides continue the picture of the top.
            uv: [corner.x * TEXTURE, (corner.y + corner.z) * TEXTURE],
            bones: [0; 4],
            weights: [u16::MAX, 0, 0, 0],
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
    if thickness > 0.0 {
        for i in 0..outline.len() {
            let next = (i + 1) % outline.len();
            add(&[bottom[i], bottom[next], top[next], top[i]]);
        }
    }
    (vertices, indices)
}
