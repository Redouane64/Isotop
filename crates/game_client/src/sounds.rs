// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player hears.
//!
//! The client knows how everything in the map moves, so it finds out by itself
//! what starts and stops. The server only has to say which buttons were pressed.

use crate::invisible::show_sound_at;
use crate::movers::Movers;
use crate::ongoing::{Around, Humming, Ongoing};
use crate::pieces::Kind;
use assets::{Assets, Error, Material, Sound, Surface};
use audio_api::*;
use content::Found;
use game_shared::{STEP_RANGE, TICKS_PER_SECOND};
use glam::Vec3;
use map_api::Map;
use physics_api::{Motion, Physics};
use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::time::Duration;
use world::{SoundArea, Track};

/// How far away machines can be heard, in metres.
const MACHINE_RANGE: f32 = 22.0;
const BREAK_RANGE: f32 = 25.0;
const BUTTON_RANGE: f32 = 12.0;
/// Files that a server and view scripts can name in one game. The project of the player
/// has to have them, so this only bounds what others cost.
const MAX_NAMED: usize = 256;
/// The same for materials that a server names, and for what they are made of.
const MAX_SURFACES: usize = 256;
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
    /// What the server and view scripts have named so far.
    named: BTreeMap<String, FromFile>,
    /// The materials that the server has named so far.
    materials: BTreeMap<String, Found<Material>>,
    /// What sounds were played on so far, such as `metal`.
    surfaces: BTreeMap<String, Found<Surface>>,
    /// For each mover of the map.
    heard: Vec<Heard>,
    /// Those of menus, which outlast a game.
    of_menus: BTreeMap<String, FromFile>,
    /// What plays in the world.
    playing: Vec<Playing>,
    /// What view scripts play, which is nowhere.
    alone: Vec<PlayingId>,
    ongoing: Ongoing,
    ear: Vec3,
    formats: MusicFormats,
    /// What should play, and what does if its file could be read.
    music: Option<(Track, Option<PlayingId>)>,
    /// The same for a menu. The music of the game waits meanwhile.
    menu_music: Option<(String, Option<PlayingId>)>,
    is_paused: bool,
    is_music_held: bool,
    is_menu_music_held: bool,
    /// When `listen` was called last.
    listened: Duration,
}

pub(crate) struct Playing {
    pub id: PlayingId,
    pub position: Vec3,
    /// What makes the sound is never in its own way.
    pub mover: Option<usize>,
    /// From 0 to 1.
    pub muffled: f32,
}

impl Playing {
    /// Someone walks around a corner, and nothing should jump. `passed` is how many seconds
    /// have passed.
    pub fn follow_walls(
        &mut self,
        audio: &mut dyn Audio,
        physics: &dyn Physics,
        ear: Vec3,
        passed: f32,
    ) {
        let wall = is_behind_wall(physics, ear, self.position, self.mover);
        let wanted = f32::from(u8::from(wall));
        if self.muffled != wanted {
            let most = passed / MUFFLING;
            self.muffled += (wanted - self.muffled).clamp(-most, most);
            audio.muffle(self.id, self.muffled);
        }
    }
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

const START: &str = "move-start";
const STOP: &str = "move-stop";
const BUTTON: &str = "button";

fn own_break(kind: Kind) -> String {
    format!("break-{}", kind.name())
}

/// The files in the folder `sounds` that every game plays, without their ending.
pub fn own_sounds() -> [String; 7] {
    let [wood, glass, metal, stone] = Kind::ALL.map(own_break);
    let [start, stop, button] = [START, STOP, BUTTON].map(String::from);
    [start, stop, button, wood, glass, metal, stone]
}

impl Sounds {
    pub fn new(
        mut audio: Box<dyn Audio>,
        formats: MusicFormats,
        assets: &Assets,
    ) -> Result<Self, AudioError> {
        const RATE: u32 = 48_000;
        let click = audio.create_sound(&SoundData {
            rate: RATE,
            samples: &click(RATE),
        })?;
        let mut load = |name: &str| FromFile::load(audio.as_mut(), assets, name);
        let [start, stop, button, wood, glass, metal, stone] = own_sounds();
        Ok(Self {
            click,
            start: load(&start)?,
            stop: load(&stop)?,
            button: load(&button)?,
            breaks: [load(&wood)?, load(&glass)?, load(&metal)?, load(&stone)?],
            named: BTreeMap::new(),
            materials: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            of_menus: BTreeMap::new(),
            audio,
            heard: Vec::new(),
            playing: Vec::new(),
            alone: Vec::new(),
            ongoing: Ongoing::default(),
            ear: Vec3::ZERO,
            formats,
            music: None,
            menu_music: None,
            is_paused: false,
            is_music_held: false,
            is_menu_music_held: false,
            listened: Duration::ZERO,
        })
    }

    /// Uses the newest version of every file.
    pub fn refresh(&mut self) -> Result<(), AudioError> {
        let _time = measurements::time("audio");
        let machines = [&mut self.start, &mut self.stop, &mut self.button];
        let own = machines.into_iter().chain(&mut self.breaks);
        let named = self.named.values_mut().chain(self.of_menus.values_mut());
        for sound in own.chain(named) {
            if sound.file.refresh() {
                self.audio.destroy_sound(sound.id);
                sound.id = create(self.audio.as_mut(), sound.file.get())?;
            }
        }
        for material in self.materials.values_mut() {
            material.refresh();
        }
        for surface in self.surfaces.values_mut() {
            surface.refresh();
        }
        Ok(())
    }

    /// Ends all that is heard of a game, and forgets it.
    pub fn end_game(&mut self) {
        self.ongoing.end(self.audio.as_mut());
        for playing in self.playing.drain(..) {
            self.audio.stop(playing.id);
        }
        // Some of these play without a place.
        for sound in std::mem::take(&mut self.named).into_values() {
            self.audio.destroy_sound(sound.id);
        }
        if let Some((_, Some(id))) = self.music.take() {
            self.audio.stop(id);
        }
        self.materials.clear();
        self.surfaces.clear();
        self.heard.clear();
        self.alone.clear();
        self.is_paused = false;
    }

    /// From 0 to 1.
    pub fn set_volume(&mut self, group: Group, volume: f32) {
        self.audio.set_volume(group, volume);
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
            muffled: 0.0,
        })?;
        Ok(())
    }

    /// Plays a sound that the server names.
    pub fn play(
        &mut self,
        physics: Option<&dyn Physics>,
        assets: &Assets,
        sound: &world::Sound,
    ) -> Result<(), AudioError> {
        let surface = sound.material().and_then(|name| self.made_of(assets, name));
        self.play_named(physics, assets, sound, surface.as_deref(), 100)
    }

    /// What a material that the server names is made of. `None` after too many others.
    fn made_of(&mut self, assets: &Assets, material: &str) -> Option<String> {
        if !self.materials.contains_key(material) {
            if self.materials.len() == MAX_SURFACES {
                return None;
            }
            let found = content::material(assets, material);
            self.materials.insert(material.into(), found);
        }
        self.materials[material].get().surface.clone()
    }

    /// Something happens in the animation of a player, who is on this surface, such as
    /// `metal`.
    pub fn step(
        &mut self,
        physics: Option<&dyn Physics>,
        assets: &Assets,
        name: &str,
        at: Vec3,
        surface: Option<&str>,
    ) -> Result<(), AudioError> {
        match world::Sound::new(name, at, STEP_RANGE) {
            // There are many, and nothing depends on them.
            Ok(sound) => self.play_named(physics, assets, &sound, surface, 50),
            Err(_) => Ok(()),
        }
    }

    /// Plays a sound of a view script, which is nowhere in the world.
    pub fn play_alone(&mut self, assets: &Assets, name: &str) -> Result<(), AudioError> {
        let _time = measurements::time("audio");
        if let Some(sound) = self.named(assets, name)? {
            let id = self.audio.play(&Play {
                sound,
                place: None,
                volume: 1.0,
                group: Group::Effects,
                // Many of them must not silence the world.
                priority: 40,
                repeat: false,
                muffled: 0.0,
            })?;
            self.alone.retain(|id| self.audio.is_playing(*id));
            self.alone.push(id);
        }
        Ok(())
    }

    /// Plays a sound of a menu.
    pub fn play_menu(&mut self, assets: &Assets, name: &str) -> Result<(), AudioError> {
        let _time = measurements::time("audio");
        if !self.of_menus.contains_key(name) {
            let file = FromFile::load(self.audio.as_mut(), assets, name)?;
            self.of_menus.insert(name.into(), file);
        }
        self.audio.play(&Play {
            sound: self.of_menus[name].id,
            place: None,
            volume: 1.0,
            group: Group::Interface,
            priority: 128,
            repeat: false,
            muffled: 0.0,
        })?;
        Ok(())
    }

    /// Plays this music of a menu instead of that of the game, or no longer.
    pub fn play_menu_music(
        &mut self,
        assets: &Assets,
        name: Option<&str>,
    ) -> Result<(), AudioError> {
        if self.menu_music.as_ref().map(|(name, _)| &**name) == name {
            return Ok(());
        }
        if let Some((_, Some(id))) = self.menu_music.take() {
            self.audio.stop(id);
        }
        if let Some(name) = name {
            let id = self.start_music(assets, name)?;
            self.menu_music = Some((name.into(), id));
        }
        self.hold_music();
        Ok(())
    }

    /// Everything of the game stands still, or goes on.
    pub fn pause(&mut self, is_paused: bool) {
        if std::mem::replace(&mut self.is_paused, is_paused) == is_paused {
            return;
        }
        let placed = self.playing.iter().map(|playing| playing.id);
        for id in placed.chain(self.alone.iter().copied()) {
            self.audio.hold(id, is_paused);
        }
        self.ongoing.hold(self.audio.as_mut(), is_paused);
        self.hold_music();
    }

    /// The music of a menu stands still, or goes on. It also plays while the game is paused.
    pub fn pause_menu_music(&mut self, is_paused: bool) {
        if std::mem::replace(&mut self.is_menu_music_held, is_paused) != is_paused
            && let Some((_, Some(id))) = self.menu_music
        {
            self.audio.hold(id, is_paused);
        }
    }

    fn hold_music(&mut self) {
        let is_held = self.is_paused || self.menu_music.is_some();
        if let Some((_, Some(id))) = self.music
            && self.is_music_held != is_held
        {
            self.audio.hold(id, is_held);
            self.is_music_held = is_held;
        }
    }

    /// `None` after too many others.
    fn named(&mut self, assets: &Assets, name: &str) -> Result<Option<SoundId>, AudioError> {
        find_named(&mut self.named, self.audio.as_mut(), assets, name)
    }

    /// Plays what goes on around the ears of [`listen`](Self::listen), and the area that they
    /// are in. `sounds` and `areas` are all that the server told.
    pub fn go_on(
        &mut self,
        physics: &dyn Physics,
        assets: &Assets,
        sounds: &[Humming],
        areas: &[(u32, SoundArea)],
    ) -> Result<(), AudioError> {
        if self.is_paused {
            return Ok(());
        }
        let _time = measurements::time("audio");
        let named = &mut self.named;
        let mut find = |audio: &mut dyn Audio, name: &str| find_named(named, audio, assets, name);
        let around = Around {
            ear: self.ear,
            now: self.listened,
            physics,
            sounds,
            areas,
        };
        self.ongoing.follow(self.audio.as_mut(), &mut find, &around)
    }

    /// The sound that the project plays on this surface instead of the one with this name.
    fn instead(&mut self, assets: &Assets, name: &str, surface: &str) -> Option<String> {
        if !self.surfaces.contains_key(surface) {
            if self.surfaces.len() == MAX_SURFACES {
                return None;
            }
            let file = format!("surfaces/{surface}.toml");
            let found = Found::new(assets, file, Some(Surface::default()));
            self.surfaces.insert(surface.into(), found);
        }
        self.surfaces[surface].get().sounds.get(name).cloned()
    }

    fn play_named(
        &mut self,
        physics: Option<&dyn Physics>,
        assets: &Assets,
        sound: &world::Sound,
        surface: Option<&str>,
        priority: u8,
    ) -> Result<(), AudioError> {
        let instead = surface.and_then(|surface| self.instead(assets, sound.name(), surface));
        let name = instead.as_deref().unwrap_or(sound.name());
        let Some(id) = self.named(assets, name)? else {
            return Ok(());
        };
        show_sound_at(|| name.into(), sound.place());
        let place = Place {
            position: sound.place(),
            range: sound.range(),
        };
        self.play_at(physics, id, place, None, priority)
    }

    /// Something of this kind breaks here.
    pub fn shatter(
        &mut self,
        physics: Option<&dyn Physics>,
        kind: Kind,
        at: Vec3,
    ) -> Result<(), AudioError> {
        show_sound_at(|| own_break(kind), at);
        let place = Place {
            position: at,
            range: BREAK_RANGE,
        };
        self.play_at(physics, self.breaks[kind as usize].id, place, None, 110)
    }

    /// Hears with the player's ears. Call it before the others, once for each picture.
    /// `physics` knows what is in the way of the sounds.
    pub fn listen(&mut self, position: Vec3, yaw: f32, physics: &dyn Physics, now: Duration) {
        let _time = measurements::time("audio");
        self.ear = position;
        self.audio.set_listener(Listener { position, yaw });
        let passed = now.saturating_sub(self.listened).as_secs_f32();
        self.listened = now;
        let audio = &mut self.audio;
        self.playing.retain_mut(|playing| {
            if !audio.is_playing(playing.id) {
                return false;
            }
            playing.follow_walls(audio.as_mut(), physics, position, passed);
            true
        });
    }

    /// Plays a sound in the world.
    fn play_at(
        &mut self,
        physics: Option<&dyn Physics>,
        sound: SoundId,
        place: Place,
        mover: Option<usize>,
        priority: u8,
    ) -> Result<(), AudioError> {
        let _time = measurements::time("audio");
        let Place { position, .. } = place;
        let wall = physics.is_some_and(|p| is_behind_wall(p, self.ear, position, mover));
        let muffled = f32::from(u8::from(wall));
        let id = self.audio.play(&Play {
            sound,
            place: Some(place),
            volume: 1.0,
            group: Group::Effects,
            priority,
            repeat: false,
            muffled,
        })?;
        self.playing.push(Playing {
            id,
            position,
            mover,
            muffled,
        });
        Ok(())
    }

    /// Plays this again and again, or nothing. Without the file, or if that has a
    /// mistake, there is silence, and the log says why.
    pub fn play_music(&mut self, assets: &Assets, track: Option<&Track>) -> Result<(), AudioError> {
        if self.music.as_ref().map(|(track, _)| track) == track {
            return Ok(());
        }
        if let Some((_, Some(id))) = self.music.take() {
            self.audio.stop(id);
        }
        let Some(track) = track else {
            return Ok(());
        };
        let id = self.start_music(assets, track.name())?;
        self.music = Some((track.clone(), id));
        self.is_music_held = false;
        self.hold_music();
        Ok(())
    }

    fn start_music(
        &mut self,
        assets: &Assets,
        name: &str,
    ) -> Result<Option<PlayingId>, AudioError> {
        let _time = measurements::time("audio");
        let stream = open_music(assets, &self.formats, name);
        let warn = |problem: &String| tracing::warn!(name, problem, "no music");
        let stream = stream.inspect_err(warn).ok();
        let play = |stream| self.audio.play_stream(stream, Group::Music, true);
        stream.map(play).transpose()
    }

    /// Plays what has happened to doors, lifts, buttons and the like since the
    /// last call.
    pub fn follow(
        &mut self,
        physics: Option<&dyn Physics>,
        map: &Map,
        movers: &Movers,
    ) -> Result<(), AudioError> {
        let _time = measurements::time("audio");
        self.heard.resize(map.movers.len(), Heard::default());
        let tick = movers.tick();
        let mut news = Vec::new();
        for (i, (heard, motion)) in self.heard.iter_mut().zip(movers.motions()).enumerate() {
            let (starts, stops) = heard.follow(motion, tick);
            if starts {
                news.push((i, START, self.start.id, MACHINE_RANGE));
            }
            if stops {
                news.push((i, STOP, self.stop.id, MACHINE_RANGE));
            }
        }
        for &(i, press) in movers.presses() {
            if let Some(heard) = self.heard.get_mut(i)
                && heard.press.is_none_or(|last| press > last)
            {
                heard.press = Some(press);
                news.push((i, BUTTON, self.button.id, BUTTON_RANGE));
            }
        }
        for (i, name, sound, range) in news {
            let Some((min, max)) = map.mover_bounds(i) else {
                continue;
            };
            let pose = movers.pose(i).unwrap_or_default();
            let place = Place {
                position: pose.apply((min + max) / 2.0),
                range,
            };
            show_sound_at(|| name.into(), place.position);
            self.play_at(physics, sound, place, Some(i), 100)?;
        }
        Ok(())
    }
}

/// Seconds until something that goes behind a wall is as quiet as it gets.
const MUFFLING: f32 = 0.2;

/// What is closer to a sound than this, in metres, is what makes it, or what it is on.
const OWN: f32 = 0.5;

/// Looks along the straight line only. Sounds that come around a corner are muffled as
/// well.
pub(crate) fn is_behind_wall(
    physics: &dyn Physics,
    ear: Vec3,
    sound: Vec3,
    mover: Option<usize>,
) -> bool {
    let way = sound - ear;
    let hit = physics.trace(ear, way);
    hit.is_some_and(|hit| {
        let is_own = hit.mover.is_some() && hit.mover == mover;
        !is_own && (1.0 - hit.share) * way.length() > OWN
    })
}

/// Of a file.
const MAX_MUSIC_BYTES: usize = 64 * 1024 * 1024;

/// Music by its name, from the first file that can be played. An error says what is wrong.
pub fn open_music(
    assets: &Assets,
    formats: &MusicFormats,
    name: &str,
) -> Result<Box<dyn Stream>, String> {
    let mut problem = None;
    for format in &formats.0 {
        let file = format!("music/{name}.{}", format.ending);
        let bytes = match assets.read(&file, MAX_MUSIC_BYTES) {
            Ok(bytes) => bytes,
            Err(Error::Missing) => continue,
            Err(error) => {
                problem = Some(format!("{file}: {error}"));
                continue;
            }
        };
        match (format.open)(bytes.into()) {
            Ok(stream) => return Ok(stream),
            Err(error) => problem = Some(format!("{file} {error}")),
        }
    }
    Err(problem.unwrap_or_else(|| "there is no such file in the folder music".into()))
}

impl Heard {
    /// Whether it starts to move, or turns around, and whether it stops.
    fn follow(&mut self, motion: Motion, tick: u32) -> (bool, bool) {
        let time = motion.time().filter(|_| motion.leads_away());
        if let Some((start, _)) = time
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

/// `None` after too many others.
fn find_named(
    named: &mut BTreeMap<String, FromFile>,
    audio: &mut dyn Audio,
    assets: &Assets,
    name: &str,
) -> Result<Option<SoundId>, AudioError> {
    if !named.contains_key(name) {
        if named.len() == MAX_NAMED {
            return Ok(None);
        }
        named.insert(name.into(), FromFile::load(audio, assets, name)?);
    }
    Ok(named.get(name).map(|sound| sound.id))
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
    use physics_api::Pose;

    #[test]
    fn a_motion_is_heard_once_even_if_the_time_goes_back() {
        let away = Motion::line(Pose::HOME, Vec3::X * 5.0, 100, 0.1);
        let mut heard = Heard::default();
        let mut listen = |motion, ticks: &[u32]| {
            let news = ticks.iter().map(|tick| heard.follow(motion, *tick));
            news.collect::<Vec<_>>()
        };
        let (none, start, stop) = ((false, false), (true, false), (false, true));
        let news = listen(away, &[99, 100, 101, 100, 102, 150, 149, 150]);
        assert_eq!(news, [none, none, start, none, none, stop, none, none]);
        // It turns around on its way, and then something blocks it.
        let back = Motion::line((Vec3::X * 3.5).into(), Vec3::ZERO, 135, 0.1);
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
            let attempt = Motion::line(Pose::HOME, Vec3::X * 10.0, start, 0.1);
            (start..start + 3).for_each(|tick| listen(attempt, tick));
            (start + 3..start + 16).for_each(|tick| listen(still, tick));
        }
        // Then the way is free.
        let last = Motion::line(Pose::HOME, Vec3::X * 10.0, 1000, 0.1);
        (1000..1200).for_each(|tick| listen(last, tick));
        assert_eq!((starts, stops), (1, 2));
    }

    #[test]
    fn who_joins_hears_only_what_is_new() {
        let long = Motion::line(Pose::HOME, Vec3::X * 100.0, 100, 0.1);
        let mut heard = Heard::default();
        assert_eq!(heard.follow(long, 101 + LATE), (false, false));
        assert_eq!(heard.follow(long, 1100), (false, true));
    }
}
