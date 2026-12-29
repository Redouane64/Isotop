// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the engine and any audio system.
//!
//! Nothing here names a library or a device. Games say *what* can be heard and
//! where; each backend decides *how*. Conventions:
//!
//! * World space is right-handed with +Z up, in metres, as for renderers.
//! * Volumes go from 0 to 1. Others count as the nearest of these, and NaN as 0.
//! * A sound with a place is silent while that or the listener is not finite. That
//!   is not an error, because a wrong number must not stop a game.

use glam::Vec3;
use std::fmt;

/// Ids are never reused within an audio system, so a stale id is always unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoundId(pub u32);

/// One playing of a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlayingId(pub u64);

/// A single channel. It should begin and end in silence, and one that is
/// repeated should end as it begins. Otherwise it clicks there.
#[derive(Clone, Copy, Debug)]
pub struct SoundData<'a> {
    /// Samples per second.
    pub rate: u32,
    pub samples: &'a [i16],
}

impl SoundData<'_> {
    pub const MAX_RATE: u32 = 192_000;
    /// 23 minutes at 48,000 samples per second.
    pub const MAX_SAMPLES: usize = 1 << 26;

    /// Backends call this before they use it.
    pub fn validate(&self) -> Result<(), AudioError> {
        if self.rate == 0 || self.rate > Self::MAX_RATE {
            return Err(AudioError::InvalidData("sample rate out of range"));
        }
        if self.samples.is_empty() || self.samples.len() > Self::MAX_SAMPLES {
            return Err(AudioError::InvalidData("sound length out of range"));
        }
        Ok(())
    }
}

/// What a player can set the volume of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Everything in the world.
    Effects,
    Music,
    /// Menus and the HUD.
    Interface,
}

impl Group {
    pub const COUNT: usize = 3;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub position: Vec3,
    /// How far away it becomes silent.
    pub range: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Play {
    pub sound: SoundId,
    /// Without one, it sounds the same wherever the listener is.
    pub place: Option<Place>,
    pub volume: f32,
    pub group: Group,
    /// When too many sounds play, the one with the lowest number is dropped.
    /// Among equals it is the quietest, and then the oldest.
    pub priority: u8,
    /// Starts again at its end until it is stopped.
    pub repeat: bool,
}

/// Whose ears the sounds reach, normally at the camera.
#[derive(Clone, Copy, Debug, Default)]
pub struct Listener {
    pub position: Vec3,
    /// Radians around +Z; 0 looks along +X.
    pub yaw: f32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum AudioError {
    InvalidData(&'static str),
    UnknownSound(SoundId),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidData(why) => write!(f, "invalid data: {why}"),
            Self::UnknownSound(id) => write!(f, "unknown sound {}", id.0),
        }
    }
}

impl std::error::Error for AudioError {}

pub trait Audio {
    fn create_sound(&mut self, data: &SoundData) -> Result<SoundId, AudioError>;
    /// Stops it wherever it plays.
    fn destroy_sound(&mut self, id: SoundId);
    /// The sound may be dropped at once if more important ones play.
    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError>;
    /// Does nothing if it has ended or was dropped, which can happen at any time.
    fn stop(&mut self, id: PlayingId);
    /// Whether it has not ended, and was neither stopped nor dropped. Without a
    /// device, a system may let a sound that does not repeat end at once.
    fn is_playing(&self, id: PlayingId) -> bool;
    /// Like `stop`, does nothing if it has ended. Neither if it has no place.
    fn move_to(&mut self, id: PlayingId, position: Vec3);
    fn set_listener(&mut self, listener: Listener);
    /// 1 until it is set.
    fn set_volume(&mut self, group: Group, volume: f32);
}
