// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns playing sounds into stereo samples on the CPU, and plays them on the
//! sound device of the computer.
//!
//! [`Mixer`] calculates the samples and needs no device. [`Player`] feeds a
//! device from it, and [`MixerModule`] does so with the real one.
//!
//! Time is cut into steps of 5 ms. What the game changes counts from the next
//! step on, and volumes slide to their new value within it. So nothing clicks,
//! and the result does not depend on how many samples are asked for at a time.

mod device;
mod player;

pub use device::MixerModule;
pub use player::{Feed, Open, Player};

use audio_api::*;
use glam::Vec3;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_4;
use std::sync::Arc;

/// How many sounds play at once. Those that were dropped or stopped fade out in
/// addition, for one step.
pub const MAX_VOICES: usize = 64;

const STEPS_PER_SECOND: u32 = 200;

/// Some devices are faster than any sound may be.
const MAX_RATE: u32 = 768_000;

/// Louder samples are pressed together, so that none is above 1.
const LIMIT_FROM: f32 = 0.8;

#[derive(Clone)]
struct Sound {
    rate: u32,
    samples: Arc<[i16]>,
}

#[derive(PartialEq)]
enum State {
    /// Not heard yet, so it can go without fading out.
    New,
    Playing,
    /// Fades out in the next step.
    Stopped,
    Fading,
    Ended,
}

struct Voice {
    id: PlayingId,
    play: Play,
    sound: Sound,
    state: State,
    /// Where it is in the samples, and how far it goes for each one that comes
    /// out in this step. The low 32 bits are the fraction.
    at: u64,
    advance: u64,
    /// Volume on the left and right: now, at the end of the step, and the
    /// change for each sample.
    volume: [f32; 2],
    target: [f32; 2],
    slope: [f32; 2],
}

pub struct Mixer {
    rate: u32,
    sounds: HashMap<SoundId, Sound>,
    /// Destroyed, but maybe still fading out. They are kept so that `mix` never
    /// frees memory, which could take long.
    destroyed: Vec<Arc<[i16]>>,
    voices: Vec<Voice>,
    listener: Listener,
    volumes: [f32; Group::COUNT],
    last_sound: u32,
    last_playing: u64,
    left_in_step: usize,
}

impl Mixer {
    /// `rate` is how many samples come out for each second.
    pub fn new(rate: u32) -> Result<Self, AudioError> {
        let mut mixer = Self {
            rate: 0,
            sounds: HashMap::new(),
            destroyed: Vec::new(),
            // In one step, all can be replaced while others still fade out.
            voices: Vec::with_capacity(3 * MAX_VOICES),
            listener: Listener::default(),
            volumes: [1.0; Group::COUNT],
            last_sound: 0,
            last_playing: 0,
            left_in_step: 0,
        };
        mixer.set_rate(rate)?;
        Ok(mixer)
    }

    /// For another device. Sounds go on where they are.
    pub fn set_rate(&mut self, rate: u32) -> Result<(), AudioError> {
        if !(STEPS_PER_SECOND..=MAX_RATE).contains(&rate) {
            return Err(AudioError::InvalidData("sample rate out of range"));
        }
        self.rate = rate;
        self.left_in_step = 0;
        Ok(())
    }

    /// Fills `out` with the next samples, left and right, from -1 to 1. Never
    /// allocates or frees memory, so that a sound device can call it.
    pub fn mix(&mut self, mut out: &mut [[f32; 2]]) {
        out.fill([0.0; 2]);
        while !out.is_empty() {
            if self.left_in_step == 0 {
                self.begin_step();
            }
            let count = out.len().min(self.left_in_step);
            let (now, later) = out.split_at_mut(count);
            // New ones wait for the next step, or their beginning would be lost.
            let begun = self.voices.iter_mut().filter(|v| v.state != State::New);
            begun.for_each(|voice| voice.add_to(now));
            for sample in now.as_flattened_mut() {
                *sample = limit(*sample);
            }
            self.left_in_step -= count;
            out = later;
        }
    }

    fn begin_step(&mut self) {
        let length = self.rate / STEPS_PER_SECOND;
        self.left_in_step = length as usize;
        self.voices
            .retain(|v| !matches!(v.state, State::Fading | State::Ended));
        for voice in &mut self.voices {
            voice.advance = (u64::from(voice.sound.rate) << 32) / u64::from(self.rate);
            voice.volume = voice.target;
            voice.target = heard(&voice.play, &self.listener, &self.volumes);
            match voice.state {
                State::New => {
                    voice.volume = voice.target;
                    voice.state = State::Playing;
                }
                State::Stopped => {
                    voice.target = [0.0; 2];
                    voice.state = State::Fading;
                }
                _ => {}
            }
            voice.slope =
                [0, 1].map(|side| (voice.target[side] - voice.volume[side]) / length as f32);
        }
    }

    /// The samples must be valid.
    fn add(&mut self, sound: Sound) -> SoundId {
        self.last_sound += 1;
        let id = SoundId(self.last_sound);
        self.sounds.insert(id, sound);
        id
    }

    /// Stops a sound and forgets it.
    fn remove(&mut self, id: SoundId) {
        self.voices.retain_mut(|v| v.play.sound != id || v.stop());
        self.destroyed
            .extend(self.sounds.remove(&id).map(|s| s.samples));
    }

    /// Hands over what was destroyed and has faded out, to be freed.
    fn take_unused(&mut self) -> Vec<Arc<[i16]>> {
        self.destroyed
            .extract_if(.., |s| Arc::strong_count(s) == 1)
            .collect()
    }

    /// Drops the least important voice if there are too many.
    fn make_room(&mut self) {
        let playing = || self.voices.iter().filter(|v| v.is_playing());
        if playing().count() <= MAX_VOICES {
            return;
        }
        let loudness = |voice: &Voice| {
            let [left, right] = heard(&voice.play, &self.listener, &self.volumes);
            left * left + right * right
        };
        let least = playing().min_by(|a, b| {
            let priority = a.play.priority.cmp(&b.play.priority);
            priority
                .then_with(|| loudness(a).total_cmp(&loudness(b)))
                .then(a.id.0.cmp(&b.id.0))
        });
        if let Some(id) = least.map(|voice| voice.id) {
            self.stop(id);
        }
    }
}

impl Audio for Mixer {
    fn create_sound(&mut self, data: &SoundData) -> Result<SoundId, AudioError> {
        data.validate()?;
        self.take_unused();
        Ok(self.add(Sound::copy(data)))
    }

    fn destroy_sound(&mut self, id: SoundId) {
        self.remove(id);
        self.take_unused();
    }

    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        let sound = self.sounds.get(&play.sound);
        let sound = sound.cloned().ok_or(AudioError::UnknownSound(play.sound))?;
        self.last_playing += 1;
        let id = PlayingId(self.last_playing);
        self.voices.push(Voice {
            id,
            play: *play,
            sound,
            state: State::New,
            at: 0,
            advance: 0,
            volume: [0.0; 2],
            target: [0.0; 2],
            slope: [0.0; 2],
        });
        self.make_room();
        Ok(id)
    }

    fn stop(&mut self, id: PlayingId) {
        self.voices.retain_mut(|v| v.id != id || v.stop());
    }

    fn is_playing(&self, id: PlayingId) -> bool {
        self.voices.iter().any(|v| v.id == id && v.is_playing())
    }

    fn move_to(&mut self, id: PlayingId, position: Vec3) {
        let voice = self.voices.iter_mut().find(|v| v.id == id);
        if let Some(place) = voice.and_then(|v| v.play.place.as_mut()) {
            place.position = position;
        }
    }

    fn set_listener(&mut self, listener: Listener) {
        self.listener = listener;
    }

    fn set_volume(&mut self, group: Group, volume: f32) {
        self.volumes[group as usize] = volume;
    }
}

impl Sound {
    fn copy(data: &SoundData) -> Self {
        Self {
            rate: data.rate,
            samples: data.samples.into(),
        }
    }
}

impl Voice {
    fn is_playing(&self) -> bool {
        matches!(self.state, State::New | State::Playing)
    }

    /// Returns whether it still has to fade out.
    fn stop(&mut self) -> bool {
        if self.state == State::Playing {
            self.state = State::Stopped;
        }
        self.state != State::New
    }

    /// Reads between two samples along a straight line.
    fn add_to(&mut self, out: &mut [[f32; 2]]) {
        let samples = &*self.sound.samples;
        let end = (samples.len() as u64) << 32;
        // What comes after the last sample.
        let after = if self.play.repeat { samples[0] } else { 0 };
        for [left, right] in out {
            if self.at >= end {
                if !self.play.repeat {
                    self.state = State::Ended;
                    return;
                }
                self.at %= end;
            }
            let index = (self.at >> 32) as usize;
            let part = self.at as u32 as f32 / (1_u64 << 32) as f32;
            let from = f32::from(samples[index]);
            let to = f32::from(*samples.get(index + 1).unwrap_or(&after));
            let sample = (from + (to - from) * part) / 32768.0;
            *left += sample * self.volume[0];
            *right += sample * self.volume[1];
            self.volume[0] += self.slope[0];
            self.volume[1] += self.slope[1];
            self.at += self.advance;
        }
    }
}

/// The volume of a sound in the left and right ear.
fn heard(play: &Play, listener: &Listener, groups: &[f32; Group::COUNT]) -> [f32; 2] {
    let mut volume = unit(play.volume) * unit(groups[play.group as usize]);
    // From -1 on the left to 1 on the right.
    let mut side = 0.0;
    if let Some(Place { position, range }) = play.place {
        let offset = position - listener.position;
        let distance = offset.length();
        let (sin, cos) = listener.yaw.sin_cos();
        // It must not jump from ear to ear when it passes through the listener.
        side = (offset.x * sin - offset.y * cos) / distance.max(1.0);
        if !(distance < range && range.is_finite() && side.is_finite()) {
            return [0.0; 2];
        }
        volume *= (1.0 - distance / range).powi(2);
    }
    // Both ears together get the same power, wherever it is.
    let (right, left) = ((side.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4).sin_cos();
    [volume * left, volume * right]
}

fn unit(volume: f32) -> f32 {
    // NaN is not above 0 either.
    if volume > 0.0 { volume.min(1.0) } else { 0.0 }
}

fn limit(sample: f32) -> f32 {
    let over = sample.abs() - LIMIT_FROM;
    if over <= 0.0 {
        return sample;
    }
    const ROOM: f32 = 1.0 - LIMIT_FROM;
    (LIMIT_FROM + ROOM * over / (over + ROOM)).copysign(sample)
}
