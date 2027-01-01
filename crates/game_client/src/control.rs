// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How a player sees and looks who controls something other than themselves.

use crate::session::Session;
use game_shared::protocol::{Angle, Controlling};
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
    pub fn hear(&mut self, control: Option<Controlling>, tilt: Option<(u8, Angle)>) {
        self.control = control;
        if let Some((number, pitch)) = tilt
            && self.number != Some(number)
        {
            (self.number, self.tilt) = (Some(number), Some(pitch.radians()));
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

/// How a camera that is not at the eyes looks, apart from the eyes, which look at what is
/// under the crosshair. The server knows only the look of the eyes.
#[derive(Default)]
pub struct Beside {
    was_controlling: bool,
    /// Kept while the player sees from elsewhere, for when they get their own view back.
    kept: Option<[f32; 2]>,
}

impl Beside {
    /// What to add to the look of the camera, if the server has just given the player
    /// something to control or has ended that. `beside` is from before the server said so.
    pub fn follow(&mut self, session: &Session, beside: [f32; 2]) -> [f32; 2] {
        let was_controlling = self.was_controlling;
        self.was_controlling = session.is_controlling();
        match (was_controlling, self.was_controlling) {
            (false, true) => {
                let control = session.controls().and_then(|controls| controls.control);
                let sees_elsewhere = control.is_some_and(|control| control.camera.is_some());
                self.kept = sees_elsewhere.then_some(beside);
                beside.map(|angle| -angle)
            }
            (true, false) => self.kept.take().unwrap_or_default(),
            _ => [0.0; 2],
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
