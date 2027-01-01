// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws debugging shapes as thin lines, and their labels.

use debug_shapes::Shape;
use render_api::{Camera, Draw, RenderError, Renderer};
use ui::{Rect, Ui};

/// What draws the lines. Keep it for as long as the renderer.
pub struct Wireframe {}

impl Wireframe {
    pub fn new(_renderer: &mut dyn Renderer) -> Result<Self, RenderError> {
        Ok(Self {})
    }

    /// The lines of all shapes, to draw together with the map. `height` is that of the
    /// picture in pixels, and `aspect` its width through its height.
    pub fn draws<'a, 's>(
        &'a mut self,
        _camera: &Camera,
        _height: f32,
        _aspect: f32,
        _shapes: impl Iterator<Item = &'s Shape>,
    ) -> Vec<Draw<'a>> {
        Vec::new()
    }
}

/// Writes the labels on top of the picture.
pub fn labels<'s>(
    _ui: &mut Ui,
    _screen: Rect,
    _camera: &Camera,
    _shapes: impl Iterator<Item = &'s Shape>,
) {
}
