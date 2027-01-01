// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows the hitboxes of players, to look for mistakes.

use crate::scene::{add_box, single_color};
use glam::{Mat4, Vec3};
use hitboxes::{Body, BodyPart, Hitbox};
use render_api::*;

/// How thick the lines are, in metres.
const LINE: f32 = 0.006;

/// What stands for a part in all pictures of hitboxes.
pub fn color(part: BodyPart) -> [u8; 3] {
    match part {
        BodyPart::Head => [255, 40, 40],
        BodyPart::Chest => [255, 150, 0],
        BodyPart::Stomach => [255, 240, 0],
        BodyPart::Arms => [0, 230, 90],
        BodyPart::Legs => [40, 200, 255],
    }
}

/// The edges of each hitbox of a body, in a color for its part.
pub struct Outlines(Vec<(MeshId, TextureId)>);

impl Outlines {
    pub fn new(renderer: &mut dyn Renderer, body: &Body) -> Result<Self, RenderError> {
        let outline = |hitbox: &Hitbox| {
            let (mut vertices, mut indices) = (Vec::new(), Vec::new());
            for (min, max) in edges(hitbox.min, hitbox.max) {
                add_box(&mut vertices, &mut indices, min, max);
            }
            let mesh = renderer.create_mesh(&MeshData {
                vertices: &vertices,
                indices: &indices,
                pieces: &[],
            })?;
            Ok((mesh, single_color(renderer, color(hitbox.part))?))
        };
        let outlines = body.hitboxes().iter().map(outline);
        Ok(Self(outlines.collect::<Result<_, RenderError>>()?))
    }

    /// `places` are from the same body.
    pub fn draws(&self, places: &[Mat4]) -> Vec<Draw<'static>> {
        let outlines = self.0.iter().zip(places);
        let outlines = outlines.map(|(&(mesh, albedo), place)| Draw {
            mesh,
            material: Material::Unlit { albedo },
            transform: *place,
            bones: &[],
            vertices: &[],
            lights: 0,
        });
        outlines.collect()
    }
}

/// A thin box along each edge of a box.
fn edges(min: Vec3, max: Vec3) -> impl Iterator<Item = (Vec3, Vec3)> {
    (0..12).map(move |edge| {
        let along = edge / 4;
        let (mut from, mut to) = (min, max);
        for (bit, axis) in [(along + 1) % 3, (along + 2) % 3].into_iter().enumerate() {
            let at = if edge >> bit & 1 == 0 { min } else { max };
            (from[axis], to[axis]) = (at[axis], at[axis]);
        }
        (from - LINE / 2.0, to + LINE / 2.0)
    })
}
