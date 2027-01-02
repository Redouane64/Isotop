// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns playing sounds into stereo samples on the CPU, and has speakers play them.
//!
//! [`Mixer`] calculates the samples and needs no speakers. [`Player`] feeds some from
//! it, and [`MixerModule`] does so with those that another module provides.
//!
//! Time is cut into steps of 5 ms. What the game changes counts from the next
//! step on, and volumes slide to their new value within it. So nothing clicks,
//! and the result does not depend on how many samples are asked for at a time.
//!
//! Sounds of the world that have a place also echo, as loud and as long as the game
//! says with [`Audio::set_echo`].

mod echo;
mod player;
mod source;

pub use player::Player;
use source::Source;

use audio_api::*;
use echo::Echo;
use glam::Vec3;
use modules::{Module, Provides, RegisterError, Registry};
use std::collections::{HashMap, VecDeque};
use std::f32::consts::{FRAC_PI_4, SQRT_2, TAU};
use std::sync::Arc;
use std::time::Duration;

/// How many sounds play at once. Those that were dropped or stopped fade out in
/// addition, for one step.
pub const MAX_VOICES: usize = 64;

const STEPS_PER_SECOND: u32 = 200;

/// Some devices are faster than any sound may be.
const MAX_RATE: u32 = 768_000;

/// Louder samples are pressed together, so that none is above 1.
const LIMIT_FROM: f32 = 0.8;

/// What a wall leaves of a sound: tones up to about this many a second, and this much
/// of their volume.
const MUFFLED_HERTZ: f32 = 500.0;
const MUFFLED_VOLUME: f32 = 0.6;

/// Seconds of a stream that wait to be heard.
const WAITING: u32 = 1;

/// How long to wait before looking for speakers again.
const RETRY: Duration = Duration::from_secs(2);

pub struct MixerModule;

impl Module for MixerModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "audio_mixer",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("audio")],
            needs: &["speakers"],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let player = Player::start(registry.take()?, RETRY)?;
        registry.provide::<Box<dyn Audio>>(Box::new(player))
    }
}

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

/// To be freed: the samples of sounds and of streams.
type Unused = (Vec<Arc<[i16]>>, Vec<VecDeque<[i16; 2]>>);

/// The next samples of a stream.
struct Queue {
    samples: VecDeque<[i16; 2]>,
    /// Nothing more will come.
    is_complete: bool,
}

struct Voice {
    id: PlayingId,
    play: Play,
    /// For a stream, this only has the rate.
    sound: Sound,
    stream: Option<Queue>,
    state: State,
    is_held: bool,
    /// Where it is in the samples, and how far it goes for each one that comes
    /// out in this step. The low 32 bits are the fraction.
    at: u64,
    advance: u64,
    /// Volume on the left and right: now, at the end of the step, and the
    /// change for each sample.
    volume: [f32; 2],
    target: [f32; 2],
    slope: [f32; 2],
    /// How much of each new sample comes through, which is 1 if nothing is in the way,
    /// and what came through last.
    open: f32,
    passed: f32,
}

pub struct Mixer {
    rate: u32,
    sounds: HashMap<SoundId, Sound>,
    /// Destroyed, but maybe still fading out. They are kept so that `mix` never
    /// frees memory, which could take long.
    destroyed: Vec<Arc<[i16]>>,
    /// Of streams that have ended, for the same reason.
    emptied: Vec<VecDeque<[i16; 2]>>,
    no_samples: Arc<[i16]>,
    /// Of streams that nobody else reads.
    sources: Vec<Source>,
    voices: Vec<Voice>,
    listener: Listener,
    volumes: [f32; Group::COUNT],
    echo: Echo,
    last_sound: u32,
    last_playing: u64,
    left_in_step: usize,
}

impl Mixer {
    /// `rate` is how many samples come out for each second.
    pub fn new(rate: u32) -> Result<Self, AudioError> {
        check_rate(rate)?;
        Ok(Self {
            rate,
            sounds: HashMap::new(),
            destroyed: Vec::new(),
            emptied: Vec::new(),
            no_samples: Arc::new([]),
            sources: Vec::new(),
            // In one step, all can be replaced while others still fade out.
            voices: Vec::with_capacity(3 * MAX_VOICES),
            listener: Listener::default(),
            volumes: [1.0; Group::COUNT],
            echo: Echo::new(rate, 0.0),
            last_sound: 0,
            last_playing: 0,
            left_in_step: 0,
        })
    }

    /// For another device. Sounds go on where they are, but what echoes is gone.
    pub fn set_rate(&mut self, rate: u32) -> Result<(), AudioError> {
        check_rate(rate)?;
        self.rate = rate;
        self.echo = Echo::new(rate, self.echo.amount());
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
            let mut echoing = self.echo.input(count);
            for voice in begun {
                match &mut echoing {
                    Some(input) if voice.echoes() => voice.add_to(input),
                    _ => voice.add_to(now),
                }
            }
            self.echo.add_to(now);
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
        let emptied = &mut self.emptied;
        self.voices.retain_mut(|voice| {
            let is_over = matches!(voice.state, State::Fading | State::Ended);
            if is_over && let Some(queue) = voice.stream.take() {
                emptied.push(queue.samples);
            }
            !is_over
        });
        self.echo.begin_step(self.voices.iter().any(Voice::echoes));
        for voice in &mut self.voices {
            voice.advance = (u64::from(voice.sound.rate) << 32) / u64::from(self.rate);
            voice.volume = voice.target;
            let muffled = unit(voice.play.muffled);
            let wall = 1.0 - (-TAU * MUFFLED_HERTZ / self.rate as f32).exp();
            voice.open = 1.0 + (wall - 1.0) * muffled;
            voice.target = heard(&voice.play, &self.listener, &self.volumes);
            if voice.is_held {
                voice.target = [0.0; 2];
                if voice.volume == voice.target || voice.state == State::New {
                    voice.advance = 0;
                }
            }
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
    fn take_unused(&mut self) -> Unused {
        let unused = self.destroyed.extract_if(.., |s| Arc::strong_count(s) == 1);
        let unused: Vec<_> = unused.collect();
        let room = Vec::with_capacity(self.streams());
        (unused, std::mem::replace(&mut self.emptied, room))
    }

    fn streams(&self) -> usize {
        self.voices.iter().filter(|v| v.stream.is_some()).count()
    }

    /// A stream whose samples come with `push`. They must have room in `samples`.
    fn begin_stream(&mut self, rate: u32, samples: VecDeque<[i16; 2]>, group: Group) -> PlayingId {
        // So that `mix` finds room for each.
        self.emptied.reserve(self.streams() + 1);
        let play = Play {
            sound: SoundId(0),
            place: None,
            // A sound without a place has only a part of its power in each ear.
            volume: 1.0,
            group,
            priority: u8::MAX,
            repeat: false,
            muffled: 0.0,
        };
        let sound = Sound {
            rate,
            samples: Arc::clone(&self.no_samples),
        };
        let stream = Queue {
            samples,
            is_complete: false,
        };
        self.begin(play, sound, Some(stream))
    }

    fn begin(&mut self, play: Play, sound: Sound, stream: Option<Queue>) -> PlayingId {
        self.last_playing += 1;
        let id = PlayingId(self.last_playing);
        self.voices.push(Voice {
            id,
            play,
            sound,
            stream,
            state: State::New,
            is_held: false,
            at: 0,
            advance: 0,
            volume: [0.0; 2],
            target: [0.0; 2],
            slope: [0.0; 2],
            open: 1.0,
            passed: 0.0,
        });
        self.make_room();
        id
    }

    fn stop_all(&mut self) {
        self.voices.retain_mut(Voice::stop);
    }

    fn queue(&mut self, id: PlayingId) -> Option<&mut Queue> {
        let mut playing = self.voices.iter_mut().filter(|v| v.is_playing());
        playing.find(|v| v.id == id)?.stream.as_mut()
    }

    /// How many samples a stream has room for. `None` if it has ended or was stopped.
    fn wanted(&mut self, id: PlayingId) -> Option<usize> {
        let samples = &self.queue(id)?.samples;
        Some(samples.capacity() - samples.len())
    }

    /// Adds samples, at most as many as wanted.
    fn push(&mut self, id: PlayingId, samples: &[[i16; 2]], is_complete: bool) {
        if let Some(queue) = self.queue(id) {
            queue.samples.extend(samples);
            queue.is_complete = is_complete;
        }
    }

    /// Reads the next second of each stream. [`Player`] does so by itself. Without this,
    /// streams are silent.
    pub fn read_streams(&mut self) {
        let mut sources = std::mem::take(&mut self.sources);
        sources.retain_mut(|source| {
            let Some(wanted) = self.wanted(source.id) else {
                return false;
            };
            let is_complete = source.read(wanted);
            self.push(source.id, source.next(wanted), is_complete);
            source.drop_next(wanted);
            !is_complete
        });
        self.sources = sources;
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
        Ok(self.begin(*play, sound, None))
    }

    /// Call [`Mixer::read_streams`] at least once a second.
    fn play_stream(
        &mut self,
        stream: Box<dyn Stream>,
        group: Group,
        repeat: bool,
    ) -> Result<PlayingId, AudioError> {
        let rate = stream.rate();
        SoundData::check_rate(rate)?;
        let id = self.begin_stream(rate, source::room(rate), group);
        self.take_unused();
        self.sources.push(Source::new(id, stream, repeat));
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

    fn muffle(&mut self, id: PlayingId, muffled: f32) {
        if let Some(voice) = self.voices.iter_mut().find(|v| v.id == id) {
            voice.play.muffled = muffled;
        }
    }

    fn change_volume(&mut self, id: PlayingId, volume: f32) {
        if let Some(voice) = self.voices.iter_mut().find(|v| v.id == id) {
            voice.play.volume = volume;
        }
    }

    fn change_range(&mut self, id: PlayingId, range: f32) {
        let voice = self.voices.iter_mut().find(|v| v.id == id);
        if let Some(place) = voice.and_then(|voice| voice.play.place.as_mut()) {
            place.range = range;
        }
    }

    fn hold(&mut self, id: PlayingId, is_held: bool) {
        if let Some(voice) = self.voices.iter_mut().find(|v| v.id == id) {
            voice.is_held = is_held;
        }
    }

    fn set_listener(&mut self, listener: Listener) {
        self.listener = listener;
    }

    fn set_volume(&mut self, group: Group, volume: f32) {
        self.volumes[group as usize] = volume;
    }

    fn set_echo(&mut self, echo: f32) {
        self.echo.set(echo);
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

    fn echoes(&self) -> bool {
        self.play.group == Group::Effects && self.play.place.is_some()
    }

    /// Returns whether it still has to fade out.
    fn stop(&mut self) -> bool {
        if self.state == State::Playing {
            self.state = State::Stopped;
        }
        self.state != State::New
    }

    fn add_to(&mut self, out: &mut [[f32; 2]]) {
        if self.stream.is_some() {
            self.add_stream_to(out);
        } else if self.open < 1.0 {
            self.add_sound_to::<true>(out);
        } else {
            self.add_sound_to::<false>(out);
        }
    }

    /// Reads between two samples along a straight line. Most sounds have nothing in
    /// their way, and then cost less.
    fn add_sound_to<const MUFFLED: bool>(&mut self, out: &mut [[f32; 2]]) {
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
            let sample = match MUFFLED {
                true => self.passed + (sample - self.passed) * self.open,
                false => sample,
            };
            if MUFFLED {
                self.passed = sample;
            }
            *left += sample * self.volume[0];
            *right += sample * self.volume[1];
            self.volume[0] += self.slope[0];
            self.volume[1] += self.slope[1];
            self.at += self.advance;
        }
    }
}

impl Voice {
    fn add_stream_to(&mut self, out: &mut [[f32; 2]]) {
        let Some(queue) = &mut self.stream else {
            return;
        };
        for out in out {
            while self.at >> 32 > 0 && queue.samples.pop_front().is_some() {
                self.at -= 1 << 32;
            }
            let Some(from) = queue.samples.front().filter(|_| self.at >> 32 == 0) else {
                if queue.is_complete {
                    self.state = State::Ended;
                }
                // Or the next samples are late, and it waits for them.
                return;
            };
            let to = queue.samples.get(1).unwrap_or(from);
            let part = self.at as u32 as f32 / (1_u64 << 32) as f32;
            for side in 0..2 {
                let (from, to) = (f32::from(from[side]), f32::from(to[side]));
                let sample = (from + (to - from) * part) / 32768.0;
                // Unlike a single channel, two are not shared between the ears.
                out[side] += sample * self.volume[side] * SQRT_2;
                self.volume[side] += self.slope[side];
            }
            self.at += self.advance;
        }
    }
}

/// The volume of a sound in the left and right ear.
fn heard(play: &Play, listener: &Listener, groups: &[f32; Group::COUNT]) -> [f32; 2] {
    let mut volume = unit(play.volume) * unit(groups[play.group as usize]);
    volume *= 1.0 + (MUFFLED_VOLUME - 1.0) * unit(play.muffled);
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

fn check_rate(rate: u32) -> Result<(), AudioError> {
    match rate {
        STEPS_PER_SECOND..=MAX_RATE => Ok(()),
        _ => Err(AudioError::InvalidData("sample rate out of range")),
    }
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
