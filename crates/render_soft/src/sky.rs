// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Raster, Texture, pixel};
use glam::{Vec2, Vec3};
use render_api::*;
use std::collections::HashMap;
use std::f32::consts::TAU;

impl Raster<'_> {
    /// Fills the camera's area, before anything else is drawn. `rays` is what
    /// `Camera::rays` returns.
    pub fn sky(
        &mut self,
        sky: &Sky,
        [forward, right, up]: [Vec3; 3],
        textures: &HashMap<TextureId, Texture>,
    ) -> Result<(), RenderError> {
        let panorama = sky.panorama.map(|panorama| {
            let id = panorama.texture;
            let texture = textures.get(&id).ok_or(RenderError::UnknownTexture(id))?;
            Ok((texture, panorama.height))
        });
        let panorama = panorama.transpose()?;
        let [left, top, width, height] = self.area;
        let size = Vec2::new(width as f32, height as f32);
        let pixels = self.color.as_chunks_mut::<4>().0;
        let rows = pixels.chunks_exact_mut(self.width as usize);
        for (y, row) in rows.skip(top as usize).take(height as usize).enumerate() {
            let row = &mut row[left as usize..(left + width) as usize];
            for (x, place) in row.iter_mut().enumerate() {
                let at = (Vec2::new(x as f32, y as f32) + 0.5) / size * 2.0 - 1.0;
                let way = forward + right * at.x - up * at.y;
                *place = pixel(color(sky, panorama, way.normalize()));
            }
        }
        Ok(())
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The steps that the documentation of `Sky` lists.
fn color(sky: &Sky, panorama: Option<(&Texture, f32)>, way: Vec3) -> Vec3 {
    let up = way.z.max(0.0);
    let [horizon, top, ground] = [sky.horizon, sky.top, sky.ground].map(Vec3::from);
    let mut color = top.lerp(horizon, (1.0 - up) * (1.0 - up));
    if let Some(sun) = sky.sun {
        let far = way.distance(sun.towards);
        let disc = smooth((SkySun::EDGE - far) / (SkySun::EDGE - SkySun::DISC));
        let glow = (1.0 - far / SkySun::GLOW).max(0.0).powi(4) * SkySun::GLOW_SHARE;
        color = (color + Vec3::from(sun.color) * (disc + glow)).min(Vec3::ONE);
    }
    if let Some((texture, height)) = panorama {
        let around = 0.5 - way.y.atan2(way.x) / TAU;
        let down = 1.0 - up.atan2(way.truncate().length()) / height;
        if down > 0.0 {
            let seen = texture.sample(Vec2::new(around, down), Vec2::ZERO, Vec2::ZERO);
            color = color.lerp(seen.truncate(), seen.w * (down * 4.0).min(1.0));
        }
    }
    color.lerp(ground, smooth(-way.z / Sky::HAZE))
}
