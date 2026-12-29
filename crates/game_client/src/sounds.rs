// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player hears.

use audio_api::*;
use std::f32::consts::TAU;

pub struct Sounds {
    audio: Box<dyn Audio>,
    click: SoundId,
}

impl Sounds {
    pub fn new(mut audio: Box<dyn Audio>) -> Result<Self, AudioError> {
        const RATE: u32 = 48_000;
        let click = audio.create_sound(&SoundData {
            rate: RATE,
            samples: &click(RATE),
        })?;
        Ok(Self { audio, click })
    }

    /// The use key was pressed. Only the server knows whether something reacts.
    pub fn use_key(&mut self) -> Result<(), AudioError> {
        self.audio.play(&Play {
            sound: self.click,
            place: None,
            volume: 1.0,
            group: Group::Interface,
            priority: 128,
            repeat: false,
        })?;
        Ok(())
    }
}

/// A short, soft tone that begins and ends in silence.
fn click(rate: u32) -> Vec<i16> {
    const SECONDS: f32 = 0.05;
    const HERTZ: f32 = 700.0;
    let count = (rate as f32 * SECONDS) as u32;
    let samples = (0..=count).map(|i| {
        let left = 1.0 - i as f32 / count as f32;
        let tone = (i as f32 / rate as f32 * HERTZ * TAU).sin();
        (tone * left.powi(3) * 0.3 * f32::from(i16::MAX)) as i16
    });
    samples.collect()
}
