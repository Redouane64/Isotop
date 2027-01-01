// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How a player sees and looks who controls something other than themselves.

use crate::session::Session;
use game_shared::protocol::{Angle, Controlling};
use glam::{Vec2, Vec3};
use physics_api::{Command, PlayerState, Pose};
use std::time::Duration;
use world::standing;

/// What the server said last about it. Cameras that are not at the eyes look another way
/// than the eyes, which look at what is under the crosshair. The server knows only the look
/// of the eyes, so this also keeps what the one of the camera has beside it: to the left and
/// up, in radians.
#[derive(Default)]
pub struct Controls {
    control: Option<Controlling>,
    /// The number of the last choice of the server of how far up the player looks.
    number: Option<u8>,
    /// What the player doesn't know of it yet.
    tilt: Option<f32>,
    /// How far up to turn the camera on top of that.
    upward: f32,
    /// What the camera had beside the eyes before the view went elsewhere.
    kept: Option<Vec2>,
}

impl Controls {
    /// `beside` is what the camera had beside the eyes at the last command that the server
    /// knew. Returns how far the camera turns against the eyes.
    pub fn hear(
        &mut self,
        control: Option<Controlling>,
        tilt: Option<(u8, Angle)>,
        beside: Vec2,
    ) -> Vec2 {
        let begins = self.control.is_none() && control.is_some();
        self.control = control;
        let tilt = tilt.filter(|(number, _)| self.number != Some(*number));
        let wanted = match (self.kept, self.sees_elsewhere()) {
            (None, true) => {
                self.kept = Some(beside);
                Vec2::ZERO
            }
            (Some(kept), false) => {
                self.kept = None;
                kept
            }
            // The server means the look of the camera.
            (None, false) if begins && tilt.is_some() => Vec2::ZERO,
            _ => beside,
        };
        let by = wanted - beside;
        match tilt {
            Some((number, pitch)) => {
                (self.number, self.tilt) = (Some(number), Some(pitch.radians()));
                self.upward = wanted.y;
            }
            None => self.upward += by.y,
        }
        by
    }

    /// How far up the eyes look if the player doesn't know yet that the server chose that.
    pub fn tilt(&self) -> Option<f32> {
        self.tilt
    }

    fn sees_elsewhere(&self) -> bool {
        self.control.is_some_and(|control| control.camera.is_some())
    }

    /// How a command moves the player.
    pub fn allow(&self, command: Command, state: &PlayerState) -> Command {
        match self.control {
            Some(_) => standing(command, state),
            None => command,
        }
    }

    fn limit(&self, yaw: f32, pitch: f32) -> (f32, f32) {
        match self.control.and_then(|control| control.limits) {
            Some(limits) => limits.limit(yaw, pitch),
            None => (yaw, pitch),
        }
    }
}

impl Session {
    /// Whether the player controls something, and so stands still.
    pub fn is_controlling(&self) -> bool {
        self.controls().is_some_and(|c| c.control.is_some())
    }

    /// Whether the player's view is not up to their own camera.
    pub fn sees_elsewhere(&self) -> bool {
        self.controls().is_some_and(Controls::sees_elsewhere)
    }

    /// Where the player's view is now, if that is not up to their own camera.
    pub fn controlled_camera(&self, now: Duration) -> Option<Vec3> {
        let (mover, place) = self.controls()?.control?.camera?;
        let Some(mover) = mover else {
            return Some(place);
        };
        // The server can hide it, or a map can have fewer.
        let pose = self.movers(now).get(usize::from(mover)).copied()?;
        (pose != Pose::GONE).then(|| pose.apply(place))
    }

    /// The look that the player can have and that is closest to this one.
    pub fn limit_look(&self, yaw: f32, pitch: f32) -> (f32, f32) {
        let controls = self.controls();
        controls.map_or((yaw, pitch), |controls| controls.limit(yaw, pitch))
    }

    /// How far up the camera looks from now on, which is as far as now unless the server has
    /// chosen that since the last call.
    pub fn take_pitch(&mut self, now: f32) -> f32 {
        let Some(controls) = self.controls_mut() else {
            return now;
        };
        controls.tilt.take().unwrap_or(now) + std::mem::take(&mut controls.upward)
    }
}
