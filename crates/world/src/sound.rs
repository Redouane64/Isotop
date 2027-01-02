// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::World;
use glam::Vec3;

/// Sounds that logic can start in one step. It bounds what a server has to send.
pub const MAX_SOUNDS: usize = 8;

/// Whether a stranger's text can be the name of a file without its ending.
pub fn is_name(name: &str, max: usize) -> bool {
    let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    let starts = name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
    starts && name.len() <= max && name.chars().all(valid)
}

/// Something that players near it hear once.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub(crate) name: String,
    place: Vec3,
    pub(crate) range: f32,
    material: Option<String>,
}

impl Sound {
    /// Bytes.
    pub const MAX_NAME: usize = 32;
    /// Bytes, as maps allow.
    pub const MAX_MATERIAL: usize = 64;
    /// In metres.
    pub const MAX_RANGE: f32 = 1000.0;
    /// On each axis. No shape gets further away from the middle of the map.
    pub const MAX_PLACE: f32 = 3.0 * map_api::MAX_COORDINATE;

    /// `name` is the file in the folder `sounds` without its ending. The values can
    /// come from a stranger.
    pub fn new(name: &str, place: Vec3, range: f32) -> Result<Self, String> {
        if !is_name(name, Self::MAX_NAME) {
            return Err(Self::name_error());
        }
        // False for what is not a number.
        if !place.abs().cmple(Vec3::splat(Self::MAX_PLACE)).all() {
            return Err("the sound is too far from the map".into());
        }
        if !(range > 0.0 && range <= Self::MAX_RANGE) {
            let max = Self::MAX_RANGE;
            return Err(format!(
                "a sound is heard from more than 0 to {max} metres away"
            ));
        }
        Ok(Self {
            name: name.into(),
            place,
            range,
            material: None,
        })
    }

    /// The same where something hits this material, or a texture without one. What it is
    /// made of can have another sound of its own. The name can come from a stranger.
    pub fn on(self, material: &str) -> Result<Self, String> {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
        if !(1..=Self::MAX_MATERIAL).contains(&material.len()) || !material.bytes().all(allowed) {
            return Err(format!(
                "the name of a material needs letters, digits, `-` and `_`, at most {}",
                Self::MAX_MATERIAL
            ));
        }
        Ok(Self {
            material: Some(material.into()),
            ..self
        })
    }

    pub(crate) fn name_error() -> String {
        format!(
            "the name of a sound needs small letters, digits, `-` and `_`, at most {}",
            Self::MAX_NAME
        )
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// What it is heard on, as a map calls it, if that matters.
    pub fn material(&self) -> Option<&str> {
        self.material.as_deref()
    }

    pub fn place(&self) -> Vec3 {
        self.place
    }

    /// How far away it becomes silent, in metres.
    pub fn range(&self) -> f32 {
        self.range
    }
}

impl World {
    /// Lets players hear a sound. After [`MAX_SOUNDS`] in one step it does nothing.
    pub fn play_sound(&mut self, sound: Sound) {
        if self.sounds.len() < MAX_SOUNDS {
            self.sounds.push(sound);
        }
    }

    /// What began to sound since the last step began.
    pub fn sounds(&self) -> &[Sound] {
        &self.sounds
    }
}
