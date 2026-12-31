// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What an explosion looks like: glowing pieces that fly apart and shrink.

use crate::flights::{EXPLOSION_SECONDS, Explosion};
use crate::pieces::Dice;
use crate::scene::{create_cube, single_color};
use glam::{Mat4, Quat, Vec3};
use render_api::*;
use std::f32::consts::PI;

/// Of one explosion.
const PIECES: usize = 80;
/// How far they get and how large they are, as parts of the radius of the damage.
const REACH: (f32, f32) = (0.05, 0.45);
const SIZE: (f32, f32) = (0.03, 0.12);
/// From the hottest to the coldest.
const COLORS: [[u8; 3]; 3] = [[255, 244, 190], [255, 160, 40], [190, 60, 16]];

pub(crate) struct Fire {
    pub mesh: MeshId,
    pub colors: [TextureId; 3],
}

impl Fire {
    pub fn new(renderer: &mut dyn Renderer) -> Result<Self, RenderError> {
        let mut colors = [TextureId(0); 3];
        for (color, id) in COLORS.into_iter().zip(&mut colors) {
            *id = single_color(renderer, color)?;
        }
        let mesh = create_cube(renderer)?;
        Ok(Self { mesh, colors })
    }

    /// The same for everyone who sees it.
    pub fn draws(&self, explosion: &Explosion) -> impl Iterator<Item = Draw<'static>> {
        let Self { mesh, colors } = *self;
        let Explosion {
            id,
            place,
            radius,
            age,
        } = *explosion;
        let mut dice = Dice::new(id.0 as usize);
        let share = age / EXPLOSION_SECONDS;
        // Fast at first.
        let way = 1.0 - (1.0 - share).powi(3);
        (0..PIECES).map(move |_| {
            let direction = dice.within(1.0).normalize_or(Vec3::Z);
            let reach = radius * dice.between(REACH.0, REACH.1);
            let size = radius * dice.between(SIZE.0, SIZE.1) * (1.0 - share);
            let turned = Quat::from_scaled_axis(dice.within(PI));
            // Those further out are colder.
            let heat = share + reach / radius * way + dice.between(-0.4, 0.4);
            let color = ((heat * 2.0) as usize).min(COLORS.len() - 1);
            Draw {
                mesh,
                material: Material::Unlit {
                    albedo: colors[color],
                },
                transform: Mat4::from_scale_rotation_translation(
                    Vec3::splat(size),
                    turned,
                    place + direction * reach * way,
                ),
                bones: &[],
                vertices: &[],
            }
        })
    }
}
