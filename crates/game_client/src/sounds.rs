// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player hears.
//!
//! The client knows how everything in the map moves, so it finds out by itself
//! what starts and stops. The server only has to say which buttons were pressed.

use crate::movers::Movers;
use crate::pieces::Kind;
use assets::{Assets, Sound};
use audio_api::*;
use content::Found;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use map_api::Map;
use physics_api::Motion;
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// How far away machines can be heard, in metres.
const MACHINE_RANGE: f32 = 22.0;
const BREAK_RANGE: f32 = 25.0;
const BUTTON_RANGE: f32 = 12.0;
const STEP_RANGE: f32 = 14.0;
/// Files that a server can name in one game. The project of the player has to have
/// them, so this only bounds what others cost.
const MAX_NAMED: usize = 256;
/// A start that is heard of later than this, in ticks, is no longer news. That
/// happens to players who join.
const LATE: u32 = TICKS_PER_SECOND / 2;
/// A start this soon after another, in ticks, is silent. Without this, a train
/// would rattle while it tries again and again to pass someone in its way.
const AGAIN: u32 = TICKS_PER_SECOND / 2;

pub struct Sounds {
    audio: Box<dyn Audio>,
    click: SoundId,
    start: FromFile,
    stop: FromFile,
    button: FromFile,
    /// In the order of `Kind::ALL`.
    breaks: [FromFile; 4],
    /// What the server has named so far.
    named: BTreeMap<String, FromFile>,
    /// For each mover of the map.
    heard: Vec<Heard>,
}

/// A sound of the project. Without the file there is silence.
struct FromFile {
    file: Found<Sound>,
    id: SoundId,
}

/// What was already heard of a mover. The client's idea of the time can go back
/// a little, and nothing should be heard twice.
#[derive(Clone, Copy, Default)]
struct Heard {
    /// The tick at which its last motion started.
    start: Option<u32>,
    is_moving: bool,
    /// Its last start was silent because of [`AGAIN`].
    is_retry: bool,
    press: Option<u32>,
}

impl Sounds {
    pub fn new(mut audio: Box<dyn Audio>, assets: &Assets) -> Result<Self, AudioError> {
        const RATE: u32 = 48_000;
        let click = audio.create_sound(&SoundData {
            rate: RATE,
            samples: &click(RATE),
        })?;
        let mut load = |name| FromFile::load(audio.as_mut(), assets, name);
        let [wood, glass, metal, stone] = Kind::ALL.map(|kind| format!("break-{}", kind.name()));
        Ok(Self {
            click,
            start: load("move-start")?,
            stop: load("move-stop")?,
            button: load("button")?,
            breaks: [load(&wood)?, load(&glass)?, load(&metal)?, load(&stone)?],
            named: BTreeMap::new(),
            audio,
            heard: Vec::new(),
        })
    }

    /// Uses the newest version of every file.
    pub fn refresh(&mut self) -> Result<(), AudioError> {
        let machines = [&mut self.start, &mut self.stop, &mut self.button];
        let own = machines.into_iter().chain(&mut self.breaks);
        for sound in own.chain(self.named.values_mut()) {
            if sound.file.refresh() {
                self.audio.destroy_sound(sound.id);
                sound.id = create(self.audio.as_mut(), sound.file.get())?;
            }
        }
        Ok(())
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

    /// Plays a sound that the server names.
    pub fn play(&mut self, assets: &Assets, sound: &world::Sound) -> Result<(), AudioError> {
        self.play_named(assets, sound, 100)
    }

    /// Something happens in the animation of a player.
    pub fn step(&mut self, assets: &Assets, name: &str, at: Vec3) -> Result<(), AudioError> {
        match world::Sound::new(name, at, STEP_RANGE) {
            // There are many, and nothing depends on them.
            Ok(sound) => self.play_named(assets, &sound, 50),
            Err(_) => Ok(()),
        }
    }

    fn play_named(
        &mut self,
        assets: &Assets,
        sound: &world::Sound,
        priority: u8,
    ) -> Result<(), AudioError> {
        if !self.named.contains_key(sound.name()) {
            if self.named.len() == MAX_NAMED {
                return Ok(());
            }
            let file = FromFile::load(self.audio.as_mut(), assets, sound.name())?;
            self.named.insert(sound.name().into(), file);
        }
        self.audio.play(&Play {
            sound: self.named[sound.name()].id,
            place: Some(Place {
                position: sound.place(),
                range: sound.range(),
            }),
            volume: 1.0,
            group: Group::Effects,
            priority,
            repeat: false,
        })?;
        Ok(())
    }

    /// Something of this kind breaks here.
    pub fn shatter(&mut self, kind: Kind, at: Vec3) -> Result<(), AudioError> {
        self.audio.play(&Play {
            sound: self.breaks[kind as usize].id,
            place: Some(Place {
                position: at,
                range: BREAK_RANGE,
            }),
            volume: 1.0,
            group: Group::Effects,
            priority: 110,
            repeat: false,
        })?;
        Ok(())
    }

    /// Hears with the player's ears.
    pub fn listen(&mut self, position: Vec3, yaw: f32) {
        self.audio.set_listener(Listener { position, yaw });
    }

    /// Plays what has happened to doors, lifts, buttons and the like since the
    /// last call.
    pub fn follow(&mut self, map: &Map, movers: &Movers) -> Result<(), AudioError> {
        self.heard.resize(map.movers.len(), Heard::default());
        let tick = movers.tick();
        let mut news = Vec::new();
        for (i, (heard, motion)) in self.heard.iter_mut().zip(movers.motions()).enumerate() {
            let (starts, stops) = heard.follow(motion, tick);
            if starts {
                news.push((i, self.start.id, MACHINE_RANGE));
            }
            if stops {
                news.push((i, self.stop.id, MACHINE_RANGE));
            }
        }
        for &(i, press) in movers.presses() {
            if let Some(heard) = self.heard.get_mut(i)
                && heard.press.is_none_or(|last| press > last)
            {
                heard.press = Some(press);
                news.push((i, self.button.id, BUTTON_RANGE));
            }
        }
        for (i, sound, range) in news {
            let (min, max) = map.movers[i].bounds();
            let moved = movers.place(i).unwrap_or_default();
            self.audio.play(&Play {
                sound,
                place: Some(Place {
                    position: (min + max) / 2.0 + moved,
                    range,
                }),
                volume: 1.0,
                group: Group::Effects,
                priority: 100,
                repeat: false,
            })?;
        }
        Ok(())
    }
}

impl Heard {
    /// Whether it starts to move, or turns around, and whether it stops.
    fn follow(&mut self, motion: Motion, tick: u32) -> (bool, bool) {
        let path = motion.path().filter(|(from, ..)| *from != motion.end());
        if let Some((_, start, _)) = path
            && motion.has_started(tick)
            && !motion.has_arrived(tick)
            && self.start != Some(start)
        {
            let last = self.start.replace(start);
            self.is_retry = last.is_some_and(|last| start.abs_diff(last) < AGAIN);
            self.is_moving = true;
            return (tick - start <= LATE && !self.is_retry, false);
        }
        let stops = self.is_moving && motion.has_arrived(tick);
        self.is_moving &= !stops;
        // One that got away in the end is heard when it arrives.
        let got_away = || self.start.is_some_and(|last| tick.abs_diff(last) >= AGAIN);
        (false, stops && (!self.is_retry || got_away()))
    }
}

impl FromFile {
    fn load(audio: &mut dyn Audio, assets: &Assets, name: &str) -> Result<Self, AudioError> {
        let name = format!("sounds/{name}.wav");
        let file = Found::new(assets, name, Some(Sound::silence()));
        let id = create(audio, file.get())?;
        Ok(Self { file, id })
    }
}

fn create(audio: &mut dyn Audio, sound: &Sound) -> Result<SoundId, AudioError> {
    // So that no file can end the game.
    const {
        assert!(Sound::MAX_RATE <= SoundData::MAX_RATE);
        assert!(Sound::MAX_SAMPLES <= SoundData::MAX_SAMPLES);
    }
    audio.create_sound(&SoundData {
        rate: sound.rate,
        samples: &sound.samples,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_is_heard_once_even_if_the_time_goes_back() {
        let away = Motion::still(Vec3::ZERO).towards(100, Vec3::X * 5.0, 0.1);
        let mut heard = Heard::default();
        let mut listen = |motion, ticks: &[u32]| {
            let news = ticks.iter().map(|tick| heard.follow(motion, *tick));
            news.collect::<Vec<_>>()
        };
        let (none, start, stop) = ((false, false), (true, false), (false, true));
        let news = listen(away, &[99, 100, 101, 100, 102, 150, 149, 150]);
        assert_eq!(news, [none, none, start, none, none, stop, none, none]);
        // It turns around on its way, and then something blocks it.
        let back = away.towards(135, Vec3::ZERO, 0.1);
        assert_eq!(listen(back, &[136, 137]), [start, none]);
        assert_eq!(listen(Motion::still(Vec3::X), &[137, 138]), [stop, none]);
        // Nor is a jump a movement, as of something that broke.
        assert_eq!(listen(Motion::gone(), &[139]), [none]);
    }

    #[test]
    fn a_train_that_cannot_pass_does_not_rattle() {
        let still = Motion::still(Vec3::ZERO);
        let mut heard = Heard::default();
        let (mut starts, mut stops) = (0, 0);
        let mut listen = |motion, tick| {
            let (start, stop) = heard.follow(motion, tick);
            starts += u32::from(start);
            stops += u32::from(stop);
        };
        for start in (100..1000).step_by(16) {
            let attempt = still.towards(start, Vec3::X * 10.0, 0.1);
            (start..start + 3).for_each(|tick| listen(attempt, tick));
            (start + 3..start + 16).for_each(|tick| listen(still, tick));
        }
        // Then the way is free.
        let last = still.towards(1000, Vec3::X * 10.0, 0.1);
        (1000..1200).for_each(|tick| listen(last, tick));
        assert_eq!((starts, stops), (1, 2));
    }

    #[test]
    fn who_joins_hears_only_what_is_new() {
        let long = Motion::still(Vec3::ZERO).towards(100, Vec3::X * 100.0, 0.1);
        let mut heard = Heard::default();
        assert_eq!(heard.follow(long, 101 + LATE), (false, false));
        assert_eq!(heard.follow(long, 1100), (false, true));
    }
}
