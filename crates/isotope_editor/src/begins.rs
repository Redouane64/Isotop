// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Warns when a player of `run-game` did not begin where `start` said.

use crate::maps::rounded;
use glam::{Vec3, Vec3Swizzles};
use physics_api::PlayerState;
use project::Warning;

/// Further from `start` than this, in metres, the player began somewhere else.
const ELSEWHERE: f32 = 0.5;

/// How a player began who had a `start`.
pub struct Begin {
    /// Where `start` puts the eyes.
    pub eye: Vec3,
    /// Whether a player has room there.
    pub has_room: bool,
    /// Where the feet were when the first move began. `None` until then.
    pub feet: Option<Vec3>,
    /// Whether the player was in the air then.
    pub fell: bool,
    /// Where and after how many seconds the player came to stand on something.
    pub landed: Option<(Vec3, f64)>,
}

/// A fall from `start` that is shorter than this, in metres, is not worth a warning.
const DROP: f32 = 0.25;

impl Begin {
    /// What became of a player who began in the air, unless the floor was close.
    fn fall(&self, feet: Vec3) -> Option<String> {
        let place = |place: Vec3| {
            let [x, y, z] = rounded(place);
            format!("{x} {y} {z}")
        };
        match self.landed {
            _ if !self.fell => None,
            Some((at, _)) if feet.z - at.z < DROP => None,
            Some((at, seconds)) => Some(format!("fell to {} within {seconds} seconds", place(at))),
            None => Some("was still falling when the game ended".into()),
        }
    }

    pub fn new(eye: [f32; 3], has_room: bool) -> Self {
        Self {
            eye: eye.into(),
            has_room,
            feet: None,
            fell: false,
            landed: None,
        }
    }

    /// `name` is empty for the only player, and `map` is the file to warn about.
    pub fn warning(&self, name: &str, map: &str) -> Option<Warning> {
        let feet = self.feet?;
        let who = match name.is_empty() {
            true => "the player".into(),
            false => name.to_string(),
        };
        let place = |place: Vec3| {
            let [x, y, z] = rounded(place);
            format!("{x} {y} {z}")
        };
        let height = PlayerState::at(Vec3::ZERO).eye_height();
        let (message, fix) = if !self.has_room || feet.xy().distance(self.eye.xy()) > ELSEWHERE {
            let why = match self.has_room {
                true => "someone else was in the way",
                false => "a player has no room there",
            };
            let message = format!(
                "{who} did not begin at start, because {why}, but at a player start: {}",
                place(feet)
            );
            let fix = format!(
                "Put the position of start where a standing player fits, with the eyes up to \
                 {height} m above a floor"
            );
            (message, fix)
        } else if let Some(landed) = self.fall(feet) {
            let message = format!(
                "start of {who} is in the air, with no floor below the feet: {who} {landed}"
            );
            let fix = format!("Put the position of start {height} m above the floor, or less");
            (message, fix)
        } else {
            return None;
        };
        Some(Warning {
            file: map.into(),
            line: None,
            message,
            fix: Some(fix),
        })
    }
}
