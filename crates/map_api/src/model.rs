// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models that a map places, such as a barrel. A map file only names them. What they
//! look like is in files of their own, so whoever loads the map adds the shape.

use crate::Brush;
use glam::{Mat3, Mat4, Vec3};
use std::sync::Arc;

/// Placed in one map.
pub const MAX_MODELS: usize = 2048;
/// Different ones in one map.
pub const MAX_MODEL_FILES: usize = 256;
/// Bytes in the name of one.
pub const MAX_MODEL_NAME: usize = 128;
/// How much smaller or larger a map can make one.
pub const MIN_SCALE: f32 = 0.01;
pub const MAX_SCALE: f32 = 100.0;

/// A model at a place in a map.
#[derive(Clone, Debug)]
pub struct PlacedModel {
    /// Where it is in the file, if the file has lines.
    pub line: Option<usize>,
    /// The path without folder and ending: `furniture/chair` is
    /// `models/furniture/chair.glb`.
    pub name: String,
    /// Where its origin is.
    pub position: Vec3,
    /// Turns it around its origin.
    pub rotation: Mat3,
    pub scale: f32,
    pub solid: Solid,
    /// Index into `Map::movers` if it belongs to an entity.
    pub mover: Option<usize>,
    /// What it looks like. `None` until someone has loaded it, and if its file is
    /// missing or broken.
    pub shape: Option<Arc<ModelShape>>,
    /// What players bump into, where the map puts it. Empty without `shape`, and if
    /// `solid` is `None`. Nothing draws it, and the textures of its faces mean nothing.
    pub brushes: Vec<Brush>,
}

/// What players bump into at a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Solid {
    /// A close convex shape around it.
    #[default]
    Hull,
    /// The box around it, turned with it.
    Box,
    /// Players walk through.
    None,
}

impl Solid {
    pub const ALL: [Self; 3] = [Self::Hull, Self::Box, Self::None];

    /// As maps call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Hull => "hull",
            Self::Box => "box",
            Self::None => "none",
        }
    }
}

/// The surface of a model, around its own origin and in its own size.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelShape {
    /// The smallest box around all of it.
    pub min: Vec3,
    pub max: Vec3,
    /// Counter-clockwise seen from the front. Without the parts that light gets
    /// through, so the box can be larger.
    pub opaque: Vec<[Vec3; 3]>,
}

impl PlacedModel {
    /// The file that it shows.
    pub fn file(&self) -> String {
        format!("models/{}.glb", self.name)
    }

    /// From the model's own space to where the map puts it.
    pub fn transform(&self) -> Mat4 {
        Mat4::from_translation(self.position) * Mat4::from_mat3(self.rotation * self.scale)
    }

    /// The smallest upright box around it. Only its origin while its shape is unknown.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let Some(shape) = &self.shape else {
            return (self.position, self.position);
        };
        // The box around the turned box: each column adds its extent.
        let turned = self.rotation * self.scale;
        let middle = self.position + turned * ((shape.min + shape.max) / 2.0);
        let half = (shape.max - shape.min) / 2.0;
        let half = turned.x_axis.abs() * half.x
            + turned.y_axis.abs() * half.y
            + turned.z_axis.abs() * half.z;
        (middle - half, middle + half)
    }
}
