// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sound::is_name;
use crate::{EntityId, Error, World};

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
    /// An entity plays this again and again instead of what played before, or nothing
    /// any more. Removing it has the same effect.
    pub fn set_music(&mut self, id: EntityId, track: Option<Track>) -> Result<(), Error> {
        self.entity(id)?;
        self.music.retain(|(other, _)| *other != id);
        self.music.extend(track.map(|track| (id, track)));
        Ok(())
    }

    /// What players hear: the latest of what entities play now.
    pub fn music(&self) -> Option<&Track> {
        self.music.last().map(|(_, track)| track)
    }
}
