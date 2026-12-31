// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What weapons are, from text files that `docs/weapons.md` describes, and the
//! rules of firing them.
//!
//! Servers and clients run this in the same way, so that a client knows at once
//! what the server will decide. Time is counted in ticks, because seconds that add
//! up would drift apart.

mod file;
mod gun;
mod pellets;

pub use gun::{Event, Gun};
pub use pellets::directions;

use world::Item;

/// Bytes of the name of a weapon, which is that of its file without the ending.
pub const MAX_NAME: usize = 32;

/// As a file in the folder `weapons` describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Weapon {
    pub model: Item,
    pub attack: Attack,
    pub ticks_between_shots: u32,
    /// Whether it goes on firing while the button is held.
    pub automatic: bool,
    /// `None` if it needs none.
    pub ammunition: Option<Ammunition>,
    pub sounds: Sounds,
    pub actions: Actions,
}

/// What one shot does. Distances are in metres.
#[derive(Clone, Debug, PartialEq)]
pub enum Attack {
    Bullets {
        /// Of each pellet.
        damage: f32,
        range: f32,
        pellets: u8,
        /// How far a pellet can be off, in degrees.
        spread: f32,
    },
    Melee {
        damage: f32,
        range: f32,
    },
    Projectile(Flight),
    Thrown(Flight),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Flight {
    /// Of a hit, without the explosion.
    pub damage: f32,
    /// In metres a second.
    pub speed: f32,
    pub bounces: bool,
    pub explosion: Option<Explosion>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Explosion {
    /// `None` if only a hit sets it off.
    pub after_ticks: Option<u32>,
    pub radius: f32,
    pub damage: f32,
    /// The name of a sound of the project.
    pub sound: Option<String>,
}

/// Counted in shots.
#[derive(Clone, Debug, PartialEq)]
pub struct Ammunition {
    pub magazine: u16,
    /// Beside a full magazine, at the start.
    pub spare: u16,
    pub max_spare: u16,
    pub reload_ticks: u32,
}

/// Names of sounds of the project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sounds {
    pub fire: Option<String>,
    pub empty: Option<String>,
    pub reload: Option<String>,
}

/// Names of actions from the file about the animations of the player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Actions {
    pub fire: Option<String>,
    pub reload: Option<String>,
}

/// How far away a shot is heard, and a click or a reload, in metres.
const SHOT_RANGE: f32 = 80.0;
const CLICK_RANGE: f32 = 15.0;

/// What players notice when something happens to a weapon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signs<'a> {
    pub sound: Option<&'a str>,
    /// How far away the sound is heard, in metres.
    pub range: f32,
    pub action: Option<&'a str>,
}

impl Weapon {
    pub fn signs(&self, event: Event) -> Signs<'_> {
        let (sounds, actions) = (&self.sounds, &self.actions);
        let (sound, range, action) = match event {
            Event::Fired => (&sounds.fire, SHOT_RANGE, &actions.fire),
            Event::Empty => (&sounds.empty, CLICK_RANGE, &None),
            Event::ReloadBegan => (&sounds.reload, CLICK_RANGE, &actions.reload),
            Event::ReloadEnded => (&None, CLICK_RANGE, &None),
        };
        Signs {
            sound: sound.as_deref(),
            range,
            action: action.as_deref(),
        }
    }

    /// Reads the text file about a weapon, which can come from a stranger.
    pub fn read(file: &[u8], ticks_per_second: u32) -> Result<Self, project::Error> {
        file::read(file, ticks_per_second)
    }
}
