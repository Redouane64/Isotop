// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::World;
use crate::sound::is_name;

/// Music that all players hear: a file of the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track(String);

impl Track {
    /// Bytes.
    pub const MAX_NAME: usize = 32;

    /// `name` is the file in the folder `music` without its ending. It can come from a
    /// stranger.
    pub fn new(name: &str) -> Result<Self, String> {
        match is_name(name, Self::MAX_NAME) {
            true => Ok(Self(name.into())),
            false => Err(format!(
                "the name of music needs small letters, digits, `-` and `_`, at most {}",
                Self::MAX_NAME
            )),
        }
    }

    pub fn name(&self) -> &str {
        &self.0
    }
}

impl World {
    /// Plays this again and again instead of what played before, or nothing.
    pub fn set_music(&mut self, track: Option<Track>) {
        self.music = track;
    }

    pub fn music(&self) -> Option<&Track> {
        self.music.as_ref()
    }
}
