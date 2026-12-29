// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Material, Texture, Transparency};
use glam::Vec3;

/// What the materials of a map mean for its light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// The average color of the picture, as linear light.
    pub color: Vec3,
    /// The average of its alpha channel.
    pub alpha: f32,
    pub transparency: Transparency,
    /// How strongly it lights up what is around it, as in a material.
    pub light: f32,
}

/// Of a picture that nobody knows.
impl Default for Surface {
    fn default() -> Self {
        Self {
            color: Vec3::splat(0.25),
            alpha: 1.0,
            transparency: Transparency::None,
            light: 0.0,
        }
    }
}

impl Surface {
    pub fn new(material: &Material, texture: &Texture) -> Self {
        // The last and smallest version of the picture is its average.
        let average = texture.rgba.last_chunk().copied().unwrap_or([128; 4]);
        let [r, g, b, a] = average.map(|n| f32::from(n) / 255.0);
        Self {
            color: Vec3::new(r * r, g * g, b * b),
            alpha: a,
            transparency: material.transparency,
            light: material.light,
        }
    }

    pub fn is_see_through(&self) -> bool {
        self.transparency != Transparency::None
    }

    /// The share of light that gets through. Glass colors it. A fence lets
    /// through as much as there are holes in it, evenly, because its wires are
    /// finer than the points where light is calculated.
    pub fn lets_through(&self) -> Vec3 {
        match self.transparency {
            Transparency::None => Vec3::ZERO,
            Transparency::CutOut => Vec3::splat(1.0 - self.alpha),
            Transparency::Blended => Vec3::ONE.lerp(self.color, self.alpha),
        }
    }

    /// The light it sends out by itself.
    pub fn shine(&self) -> Vec3 {
        self.color * self.light
    }

    /// Its numbers, for comparing.
    pub(crate) fn numbers(&self) -> [f32; 6] {
        let [r, g, b] = self.color.to_array();
        [
            r,
            g,
            b,
            self.alpha,
            f32::from(self.transparency as u8),
            self.light,
        ]
    }
}
