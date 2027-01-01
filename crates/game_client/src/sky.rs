// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the sky of a map looks like.

use crate::loading::Surface;
use crate::pictures::{Room, log_refused};
use assets::Assets;
use glam::Vec3;
use map_api::Map;
use render_api::*;
use std::f32::consts::{FRAC_PI_2, TAU};

/// Everything about a sky, ready for a renderer.
pub(crate) struct Backdrop {
    horizon: Vec3,
    top: Vec3,
    sun: Option<SkySun>,
    pub panorama: Option<Surface>,
    /// What the picture that is shown needs of the memory.
    shown_bytes: usize,
    /// Whether there is a newer picture without room.
    is_refused: bool,
}

impl Backdrop {
    /// `None` for a map without a sky, which is black.
    pub fn for_map(map: &Map, assets: &Assets) -> Option<Self> {
        let look = &map.backdrop;
        let shown = |light: Vec3| light.max(Vec3::ZERO).map(f32::sqrt).min(Vec3::ONE);
        // A clear sky is a bit pale at the horizon, and has more color above.
        // Light can be brighter than a screen, which would only show white.
        let sky = shown(map.sky / map.sky.max_element().max(1.0));
        let strongest = sky.max_element();
        let horizon = sky.lerp(Vec3::splat(strongest), 0.4);
        let top = sky * sky * 0.85 / strongest.max(f32::MIN_POSITIVE);
        let mut backdrop = Self {
            horizon: look.horizon.map_or(horizon, shown),
            top: look.top.map_or(top, shown),
            sun: map.sun.map(|sun| {
                let strongest = sun.color.max_element().max(f32::MIN_POSITIVE);
                // Keeps its hue, however bright it is.
                let color = shown(sun.color / strongest) * strongest.sqrt().min(1.0);
                SkySun {
                    towards: -sun.direction,
                    color: color.to_array(),
                }
            }),
            panorama: look.texture.as_ref().map(|name| {
                let material = content::material(assets, name);
                let texture = content::texture(assets, material.get());
                Surface { material, texture }
            }),
            shown_bytes: 0,
            is_refused: false,
        };
        backdrop.shown_bytes = backdrop.bytes();
        let is_black = backdrop.horizon == Vec3::ZERO && backdrop.top == Vec3::ZERO;
        let is_empty = is_black && backdrop.sun.is_none() && backdrop.panorama.is_none();
        (!is_empty).then_some(backdrop)
    }

    /// What its picture needs of the memory.
    pub fn bytes(&self) -> usize {
        let picture = self.panorama.as_ref();
        picture.map_or(0, |surface| surface.texture.get().rgba.len())
    }

    /// Whether there is a newer version of its picture, and room for it.
    pub fn refresh(&mut self, assets: &Assets, room: &mut Room) -> bool {
        let Some(surface) = &mut self.panorama else {
            return false;
        };
        let is_new = surface.material.refresh();
        if is_new {
            surface.texture = content::texture(assets, surface.material.get());
        }
        let is_new = surface.texture.refresh() || is_new;
        if !is_new && !self.is_refused {
            return false;
        }
        let bytes = surface.texture.get().rgba.len();
        self.is_refused = !room.replace(self.shown_bytes, bytes);
        if !self.is_refused {
            self.shown_bytes = bytes;
        } else if is_new {
            log_refused(surface.texture.name());
        }
        !self.is_refused
    }

    /// Hands its picture to the renderer.
    pub fn show(&self, renderer: &mut dyn Renderer) -> Result<Sky, RenderError> {
        let panorama = self.panorama.as_ref().map(|surface| {
            let picture = surface.texture.get();
            let texture = renderer.create_texture(&TextureData {
                width: picture.width,
                height: picture.height,
                rgba: &picture.rgba,
                wrap: Wrap::Around,
                has_smaller: true,
            })?;
            // As high as it is wide, for whoever looks at it.
            let height = TAU * picture.height as f32 / picture.width as f32;
            Ok(Panorama {
                texture,
                height: height.min(FRAC_PI_2),
            })
        });
        Ok(Sky {
            horizon: self.horizon.to_array(),
            top: self.top.to_array(),
            ground: (self.horizon * 0.8).to_array(),
            sun: self.sun,
            panorama: panorama.transpose()?,
        })
    }
}
