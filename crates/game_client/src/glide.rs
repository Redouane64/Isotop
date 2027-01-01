// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::TICK_SECONDS;
use glam::{Quat, Vec3};
use physics_api::Pose;

/// A correction is spread out unless it is larger than this.
const MAX_SMOOTHED: f32 = 4.0;
/// The same in radians, for things that turn.
const MAX_TURNED: f32 = 1.0;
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
    /// the view follow. Returns whether that was too far, so that it is there at once.
    pub fn correct(&mut self, from: Vec3, to: Vec3) -> bool {
        self.behind += from - to;
        let is_far = self.behind.length() > MAX_SMOOTHED;
        if is_far {
            *self = Self::new(to);
        }
        is_far
    }

    /// Between two ticks, with this share of the way left.
    pub fn at(&self, left: f32) -> Vec3 {
        // Exact for what stands still, unlike `lerp`: some places have a meaning.
        self.now + (self.before - self.now) * left
    }
}

/// The same for something that also turns.
#[derive(Clone, Copy, Debug, Default)]
pub struct GlidingPose {
    before: Pose,
    now: Pose,
    behind: Vec3,
    turned_behind: Quat,
}

impl GlidingPose {
    pub fn new(at: Pose) -> Self {
        Self {
            before: at,
            now: at,
            ..Self::default()
        }
    }

    pub fn advance(&mut self, to: Pose) {
        let left = FADE.powf(TICK_SECONDS);
        self.behind *= left;
        self.before = self.now;
        self.now = to.moved(self.behind);
        if self.turned_behind != Quat::IDENTITY {
            self.turned_behind = Quat::IDENTITY.slerp(self.turned_behind, left);
            let turn = (self.turned_behind * to.turn()).normalize();
            self.now = Pose::new(self.now.place(), turn, to.pivot()).unwrap_or(to);
        }
    }

    /// Like [`Glide::correct`].
    pub fn correct(&mut self, from: Pose, to: Pose) -> bool {
        let from = match from.pivot() == to.pivot() {
            true => from,
            false => from.around(to.pivot()),
        };
        self.behind += from.place() - to.place();
        if from.turn() != to.turn() {
            let turned = self.turned_behind * from.turn() * to.turn().inverse();
            self.turned_behind = turned.normalize();
        }
        let turned = self.turned_behind.angle_between(Quat::IDENTITY);
        let is_far = self.behind.length() > MAX_SMOOTHED || turned > MAX_TURNED;
        if is_far {
            *self = Self::new(to);
        }
        is_far
    }

    pub fn at(&self, left: f32) -> Pose {
        self.now.lerp(self.before, left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_still_is_exactly_there() {
        let glide = GlidingPose::new(Pose::GONE);
        assert!((0..1000).all(|i| glide.at(i as f32 / 1000.0) == Pose::GONE));
    }

    #[test]
    fn a_corrected_turn_is_caught_up_with_and_never_jumps() {
        let pose = |yaw| Pose::new(Vec3::ZERO, Quat::from_rotation_z(yaw), Vec3::X * 5.0).unwrap();
        let mut glide = GlidingPose::new(Pose::HOME);
        // It has been turning for a while.
        glide.correct(Pose::HOME, pose(0.3));
        let mut last = 0.0;
        for _ in 0..60 {
            glide.advance(pose(0.3));
            let yaw = glide.at(0.0).yaw();
            assert!(yaw >= last - 1e-4 && yaw - last < 0.08, "{last} to {yaw}");
            assert!((glide.at(0.5).yaw() - (yaw + last) / 2.0).abs() < 1e-3);
            last = yaw;
        }
        assert!((last - 0.3).abs() < 1e-3, "{last}");
        glide.correct(pose(0.3), pose(2.3));
        assert_eq!(glide.at(0.5), pose(2.3));
    }
}
