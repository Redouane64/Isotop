// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::{Vec2, vec2};

/// Part of the screen, in units: one unit is a pixel at a scale of 100%.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    pub fn new(min: Vec2, size: Vec2) -> Self {
        Self {
            min,
            max: min + size,
        }
    }

    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    /// A part of this size. `at` says where: (0, 0) is the top left corner,
    /// (0.5, 0.5) the middle and (1, 1) the bottom right corner.
    pub fn place(&self, at: Vec2, size: Vec2) -> Self {
        Self::new(self.min + (self.size() - size) * at, size)
    }

    /// Smaller by this much on each side, or larger if it is negative.
    pub fn shrink(&self, by: f32) -> Self {
        Self {
            min: self.min + by,
            max: self.max - by,
        }
    }

    /// Takes a row of this height from the top, and leaves the rest.
    pub fn cut_top(&mut self, height: f32) -> Self {
        let row = Self {
            min: self.min,
            max: vec2(self.max.x, self.min.y + height),
        };
        self.min.y += height;
        row
    }

    /// The part that is in both. It has no size if they lie apart.
    pub fn overlap(&self, other: &Self) -> Self {
        let min = self.min.max(other.min);
        Self {
            min,
            max: self.max.min(other.max).max(min),
        }
    }
}
