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
use std::any::Any;
use std::error::Error;
use std::fmt;
use std::sync::Arc;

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
        Self::check_rate(self.rate)?;
        if self.samples.is_empty() || self.samples.len() > Self::MAX_SAMPLES {
            return Err(AudioError::InvalidData("sound length out of range"));
        }
        Ok(())
    }

    /// Backends call this for streams as well.
    pub fn check_rate(rate: u32) -> Result<(), AudioError> {
        match rate {
            1..=Self::MAX_RATE => Ok(()),
            _ => Err(AudioError::InvalidData("sample rate out of range")),
        }
    }
}

/// Makes its samples while it plays, such as music from a file. It works on a thread
/// of its own, so it may take its time.
pub trait Stream: Send {
    /// Samples per second, up to `SoundData::MAX_RATE`.
    fn rate(&self) -> u32;
    /// Adds the next part, of any length, each sample for the left and right ear.
    /// Adds nothing at its end.
    fn read(&mut self, out: &mut Vec<[i16; 2]>);
    /// The next part is the first again.
    fn rewind(&mut self);
    /// How many samples it has for each ear, if its file says so without being read
    /// through. The file can be wrong.
    fn length(&self) -> Option<u64> {
        None
    }
}

/// Reads a file, which can come from a stranger. An error says what is wrong with it.
pub type OpenMusic = fn(Arc<[u8]>) -> Result<Box<dyn Stream>, String>;

/// A type of file that holds music.
#[derive(Clone, Copy)]
pub struct MusicFormat {
    /// How the names of its files end, such as `ogg`.
    pub ending: &'static str,
    pub open: OpenMusic,
}

/// Modules add theirs to it.
#[derive(Clone, Default)]
pub struct MusicFormats(pub Vec<MusicFormat>);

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
    /// How much is in its way, from 0 for nothing to 1 for a wall.
    pub muffled: f32,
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

impl Error for AudioError {}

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
    /// Like `move_to`, but for `Play::muffled`.
    fn muffle(&mut self, id: PlayingId, muffled: f32);
    /// Like `move_to`, but for `Play::volume`.
    fn change_volume(&mut self, id: PlayingId, volume: f32);
    /// Like `move_to`, but for `Place::range`. A system can keep the first one.
    fn change_range(&mut self, _id: PlayingId, _range: f32) {}
    /// Keeps it silent where it is, or lets it go on from there. It still counts as
    /// playing. Does nothing if it has ended, or in a system that can't do this.
    fn hold(&mut self, _id: PlayingId, _is_held: bool) {}
    /// Music and the like, which nothing drops. It sounds the same wherever the
    /// listener is. If it repeats, that is without a pause.
    fn play_stream(
        &mut self,
        stream: Box<dyn Stream>,
        group: Group,
        repeat: bool,
    ) -> Result<PlayingId, AudioError>;
    fn set_listener(&mut self, listener: Listener);
    /// How much everything in the world echoes that has a place, from 0 for not at all to 1
    /// as in a huge hall. 0 until it is set. A system can leave echoes out.
    fn set_echo(&mut self, _echo: f32) {}
    /// 1 until it is set.
    fn set_volume(&mut self, group: Group, volume: f32);
}

/// Where speakers get their samples. They can ask for them on any thread.
pub trait Feed: Send + Sync {
    /// How many samples the speakers play in a second.
    fn set_rate(&self, rate: u32) -> Result<(), AudioError>;
    /// Fills `out` with the next samples, left and right, from -1 to 1.
    fn fill(&self, out: &mut [[f32; 2]]);
    /// The speakers have stopped, for example because they were unplugged.
    fn fail(&self, why: &str);
}

/// Finds what the player of the game wants to hear, and starts it. It plays until the
/// value that comes back is dropped.
pub type OpenSpeakers =
    Box<dyn FnMut(Arc<dyn Feed>) -> Result<Box<dyn Any>, Box<dyn Error>> + Send>;

/// A module provides it for an audio system that calculates samples itself.
pub struct Speakers(pub OpenSpeakers);

/// Plays one sound for someone who chose it in a list, such as in the editor, and can say
/// why nobody hears it. Without one of these, a program can play it with its `Audio`. It
/// plays until the sound ends, or until this is dropped.
pub trait Audition {
    /// Plays it once, instead of what plays now. Returns at once.
    fn play(&mut self, stream: Box<dyn Stream>);
    /// Why nobody hears the last one, and what to do about it. It can take a moment until
    /// that is known.
    fn problem(&self) -> Option<String>;
}
