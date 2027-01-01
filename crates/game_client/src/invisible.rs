// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds what the client knows but nobody sees, for the debugging views of the engine.

use game_shared::Figure;
use glam::Vec3;
use hitboxes::Body;
use map_api::Map;
use physics_api::Pose;

/// A moment of the game.
pub struct Moment<'a> {
    pub map: &'a Map,
    /// Where the movers of the map are. They are where the map puts them if this ends early.
    pub movers: &'a [Pose],
    /// The share of its light that each lamp gives, as `Session::lamps` has it.
    pub lamps: &'a [f32],
    /// The players whose bodies are in the picture.
    pub figures: &'a [Figure],
    pub body: &'a Body,
    /// Where the camera is. When there is too much to show, the closest comes first.
    pub eye: Vec3,
}

/// Remembers what takes long to find. Make another one for each map.
#[derive(Default)]
pub struct Invisible {}

impl Invisible {
    /// Draws the views that are on, with `debug_shapes::draw`.
    pub fn draw(&mut self, _moment: &Moment) {}
}
