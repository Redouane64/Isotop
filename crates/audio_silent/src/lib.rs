// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! An audio system that nobody hears. It accepts and refuses the same as any
//! other, for tests and computers without sound.

use audio_api::*;
use glam::Vec3;
use modules::{Module, Provides, RegisterError, Registry};
use std::collections::HashSet;

pub struct SilentModule;

impl Module for SilentModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "audio_silent",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("audio")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide::<Box<dyn Audio>>(Box::new(Silent::default()))
    }
}

#[derive(Default)]
pub struct Silent {
    sounds: HashSet<SoundId>,
    last_sound: u32,
    last_playing: u64,
}

impl Audio for Silent {
    fn create_sound(&mut self, data: &SoundData) -> Result<SoundId, AudioError> {
        data.validate()?;
        self.last_sound += 1;
        let id = SoundId(self.last_sound);
        self.sounds.insert(id);
        Ok(id)
    }

    fn destroy_sound(&mut self, id: SoundId) {
        self.sounds.remove(&id);
    }

    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        if !self.sounds.contains(&play.sound) {
            return Err(AudioError::UnknownSound(play.sound));
        }
        self.last_playing += 1;
        Ok(PlayingId(self.last_playing))
    }

    fn stop(&mut self, _id: PlayingId) {}
    fn move_to(&mut self, _id: PlayingId, _position: Vec3) {}
    fn set_listener(&mut self, _listener: Listener) {}
    fn set_volume(&mut self, _group: Group, _volume: f32) {}
}
