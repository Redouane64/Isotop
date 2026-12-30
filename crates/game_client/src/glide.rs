// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::TICK_SECONDS;
use glam::Vec3;

/// A correction is spread out unless it is larger than this.
const MAX_SMOOTHED: f32 = 2.0;
/// How fast corrections fade from the view: the part left after a second.
const FADE: f32 = 1e-5;

/// Something on screen that follows a position calculated once a tick, without
/// showing the sudden corrections.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    before: Vec3,
    now: Vec3,
    /// What the view still has to catch up with.
    behind: Vec3,
}

impl Glide {
    pub fn new(at: Vec3) -> Self {
        Self {
            before: at,
            now: at,
            behind: Vec3::ZERO,
        }
    }

    /// One tick later it is at `to`.
    pub fn advance(&mut self, to: Vec3) {
        self.behind *= FADE.powf(TICK_SECONDS);
        self.before = self.now;
        self.now = to + self.behind;
    }

    /// It turned out to be at `to` instead of `from`, or jumped there: only let
    /// the view follow.
    pub fn correct(&mut self, from: Vec3, to: Vec3) {
        self.behind += from - to;
        if self.behind.length() > MAX_SMOOTHED {
            *self = Self::new(to);
        }
    }

    /// Between two ticks, with this share of the way left.
    pub fn at(&self, left: f32) -> Vec3 {
        // Exact for what stands still, unlike `lerp`: some places have a meaning.
        self.now + (self.before - self.now) * left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use physics_api::Motion;

    #[test]
    fn what_stands_still_is_exactly_there() {
        let gone = Motion::gone().end();
        let glide = Glide::new(gone);
        assert!((0..1000).all(|i| glide.at(i as f32 / 1000.0) == gone));
    }
}
