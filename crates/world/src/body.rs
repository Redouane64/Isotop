// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use physics_api::{Bounds, Motion};

/// The shapes that a map gives an entity. Players see them and bump into them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// Position in `map_api::Map::movers`.
    pub mover: usize,
    /// The box around the shapes, where the map puts them.
    pub bounds: Bounds,
    /// Counts [`World::tick`](crate::World::tick). Logic sets this to make the entity move.
    pub motion: Motion,
    /// Someone was in the way during the last step. The program that runs the
    /// world then replaces the motion with standing still.
    pub blocked: bool,
    /// The last tick at which it worked as a button. Logic sets this so that
    /// players hear it.
    pub pressed: Option<u32>,
}

impl Body {
    pub fn new(mover: usize, bounds: Bounds) -> Self {
        Self {
            mover,
            bounds,
            motion: Motion::default(),
            blocked: false,
            pressed: None,
        }
    }
}
