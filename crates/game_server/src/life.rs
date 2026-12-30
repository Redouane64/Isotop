// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! When players get hurt by a fall, and when the dead return.

use game_shared::{RETURN_SECONDS, TICKS_PER_SECOND};
use physics_api::{Command, PlayerState};
use world::Vitals;

/// Landing this fast, in metres per second, does no harm: a fall of 5 metres.
const SAFE_SPEED: f32 = 14.732;
/// And this takes all of the health: 17 metres. Both are those of Half-Life.
const DEADLY_SPEED: f32 = 26.01;
/// The dead return by themselves after this many seconds.
const LONGEST_DEATH: f32 = 5.0;

/// The damage to a player who was `before` one tick ago.
pub fn fall_damage(before: &PlayerState, after: &PlayerState) -> f32 {
    let speed = -before.velocity.z;
    match !before.on_ground && after.on_ground && speed > SAFE_SPEED {
        true => (speed - SAFE_SPEED) / (DEADLY_SPEED - SAFE_SPEED) * f32::from(Vitals::MAX),
        false => 0.0,
    }
}

/// Someone dead who has not returned yet.
pub struct Death {
    /// How long ago it happened.
    ticks: u32,
    /// Returning needs a new press, or whoever dies in a jump returns by accident.
    held: bool,
    asked: bool,
}

impl Death {
    pub fn new() -> Self {
        Self {
            ticks: 0,
            held: true,
            asked: false,
        }
    }

    pub fn obey(&mut self, command: &Command) {
        let pressed = command.jump || command.use_key;
        self.asked |= pressed && !self.held && self.lasted(RETURN_SECONDS);
        self.held = pressed;
    }

    /// Call it once a tick. Returns whether it is over.
    pub fn is_over(&mut self) -> bool {
        self.ticks += 1;
        self.asked || self.lasted(LONGEST_DEATH)
    }

    fn lasted(&self, seconds: f32) -> bool {
        self.ticks as f32 >= seconds * TICKS_PER_SECOND as f32
    }
}
