// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How a player sees and looks who controls something other than themselves.

use crate::session::Session;
use game_shared::protocol::Controlling;
use glam::Vec3;
use physics_api::{Command, PlayerState, Pose};
use std::time::Duration;
use world::standing;

/// What the server said last about it.
#[derive(Default)]
pub struct Controls {
    control: Option<Controlling>,
    /// The number of the last choice of the server of how far up the player looks.
    number: Option<u8>,
    /// What the player doesn't know of it yet.
    tilt: Option<f32>,
}

impl Controls {
    pub fn hear(&mut self, control: Option<Controlling>, tilt: Option<(u8, f32)>) {
        self.control = control;
        if let Some((number, pitch)) = tilt
            && self.number != Some(number)
        {
            (self.number, self.tilt) = (Some(number), Some(pitch));
        }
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

    /// How far up the player looks from now on, if the server has chosen that since the last
    /// call.
    pub fn take_tilt(&mut self) -> Option<f32> {
        self.controls_mut()?.tilt.take()
    }
}
