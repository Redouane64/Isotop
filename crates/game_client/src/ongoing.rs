// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player hears of sounds that go on, and of the area that their ears are in.

use crate::sounds::{Playing, is_behind_wall};
use audio_api::*;
use game_shared::protocol::MAX_SEEN_ONGOING;
use glam::Vec3;
use physics_api::Physics;
use std::mem;
use std::time::Duration;
use world::{OngoingSound, SoundArea};

/// How much further away than its range something stops, in metres, so that nobody at the
/// border hears it begin again and again.
const BEYOND: f32 = 2.0;
/// How long to wait before what was dropped begins again.
const AGAIN: Duration = Duration::from_secs(1);
/// With those that fade out. A hostile server could name others all the time.
const MAX_VOICES: usize = 32;
const _: () = assert!(MAX_VOICES > MAX_SEEN_ONGOING);
/// A little less than what happens once, which would be missed.
const PRIORITY: u8 = 90;

/// A sound that goes on, where it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Humming<'a> {
    /// As in `SeenOngoing`.
    pub number: u32,
    pub sound: &'a OngoingSound,
    /// `None` if what carries it isn't known at this moment, such as a player who has just
    /// gone out of sight.
    pub place: Option<Vec3>,
    /// What makes it, by its position in `Map::movers`.
    pub mover: Option<usize>,
}

/// What there is to hear now, and for whom.
pub(crate) struct Around<'a> {
    pub ear: Vec3,
    pub now: Duration,
    pub physics: &'a dyn Physics,
    pub sounds: &'a [Humming<'a>],
    pub areas: &'a [(u32, SoundArea)],
}

/// Finds the sound with a name, or `None` if there are too many.
pub(crate) type Find<'a> =
    &'a mut dyn FnMut(&mut dyn Audio, &str) -> Result<Option<SoundId>, AudioError>;

#[derive(Default)]
pub(crate) struct Ongoing {
    voices: Vec<Voice>,
    echo: Slide,
    /// Of the area that counted last.
    echo_fade: f32,
    /// When `follow` was called last.
    followed: Option<Duration>,
}

/// What should be heard now.
#[derive(Clone, Copy)]
struct Wanted<'a> {
    /// `None` for the area.
    number: Option<u32>,
    name: &'a str,
    volume: f32,
    fade: f32,
    /// None for the area, and for what stays where it was last.
    place: Option<Place>,
    mover: Option<usize>,
}

/// A sound that is wanted, or was and still fades out. It may be too far away to play.
struct Voice {
    number: Option<u32>,
    name: String,
    volume: Slide,
    fade: f32,
    place: Option<Place>,
    /// What the range of the place is on its way to.
    range: Slide,
    mover: Option<usize>,
    is_wanted: bool,
    playing: Option<Playing>,
    /// The volume that the audio system knows.
    told: f32,
    /// When it began last. It may have been dropped since.
    began: Option<Duration>,
}

/// Goes evenly to another value.
#[derive(Clone, Copy, Debug, Default)]
struct Slide {
    now: f32,
    to: f32,
    /// Seconds.
    left: f32,
}

impl Slide {
    fn at(value: f32) -> Self {
        Self {
            now: value,
            to: value,
            left: 0.0,
        }
    }

    /// Does nothing if it is on its way there.
    fn aim(&mut self, to: f32, seconds: f32) {
        if self.to != to {
            (self.to, self.left) = (to, seconds);
        }
    }

    fn pass(&mut self, seconds: f32) {
        if seconds >= self.left {
            (self.now, self.left) = (self.to, 0.0);
        } else {
            self.now += (self.to - self.now) * seconds / self.left;
            self.left -= seconds;
        }
    }

    fn is_silent(&self) -> bool {
        self.now == 0.0 && self.to == 0.0
    }
}

/// The area that counts for these ears: the smallest, and among equals the one with the
/// lowest number.
fn area_at(areas: &[(u32, SoundArea)], ear: Vec3) -> Option<&SoundArea> {
    let around = areas.iter().filter(|(_, area)| area.distance(ear) == 0.0);
    let smallest =
        around.min_by(|(a, x), (b, y)| x.size().total_cmp(&y.size()).then_with(|| a.cmp(b)));
    smallest.map(|(_, area)| area)
}

impl Ongoing {
    /// Call it once for each picture, but not while the game is paused.
    pub fn follow(
        &mut self,
        audio: &mut dyn Audio,
        find: Find,
        around: &Around,
    ) -> Result<(), AudioError> {
        let last = self.followed.replace(around.now).unwrap_or(around.now);
        let passed = around.now.saturating_sub(last).as_secs_f32();
        let area = area_at(around.areas, around.ear);
        self.slide_echo(audio, area, passed);

        let of_area = area.and_then(Wanted::of_area);
        let wanted = || around.sounds.iter().map(Wanted::of_sound).chain(of_area);
        for voice in &mut self.voices {
            voice.follow(wanted().find(|wanted| wanted.number == voice.number));
            voice.pass(passed);
        }
        // What has no place yet waits for it.
        for new in wanted().filter(|new| new.number.is_none() || new.place.is_some()) {
            if !self.voices.iter().any(|voice| voice.is(&new)) {
                self.make_room(audio);
                self.voices.push(Voice::new(&new));
            }
        }
        for voice in &mut self.voices {
            voice.play(audio, find, around, passed)?;
        }
        self.voices
            .retain(|voice| voice.is_wanted || !voice.volume.is_silent());
        Ok(())
    }

    /// Everything stands still, or goes on.
    pub fn hold(&self, audio: &mut dyn Audio, is_held: bool) {
        for playing in self
            .voices
            .iter()
            .filter_map(|voice| voice.playing.as_ref())
        {
            audio.hold(playing.id, is_held);
        }
    }

    pub fn end(&mut self, audio: &mut dyn Audio) {
        for voice in mem::take(self).voices {
            voice.stop(audio);
        }
        audio.set_echo(0.0);
    }

    fn slide_echo(&mut self, audio: &mut dyn Audio, area: Option<&SoundArea>, passed: f32) {
        self.echo_fade = area.map_or(self.echo_fade, SoundArea::fade);
        let before = self.echo.now;
        self.echo
            .aim(area.map_or(0.0, SoundArea::echo), self.echo_fade);
        self.echo.pass(passed);
        if self.echo.now != before {
            audio.set_echo(self.echo.now);
        }
    }

    /// Ends the oldest that only fades out.
    fn make_room(&mut self, audio: &mut dyn Audio) {
        if self.voices.len() >= MAX_VOICES
            && let Some(i) = self.voices.iter().position(|voice| !voice.is_wanted)
        {
            self.voices.remove(i).stop(audio);
        }
    }
}

impl<'a> Wanted<'a> {
    fn of_sound(humming: &Humming<'a>) -> Self {
        let sound = humming.sound;
        Self {
            number: Some(humming.number),
            name: sound.name(),
            volume: sound.volume(),
            fade: sound.fade(),
            place: humming.place.map(|position| Place {
                position,
                range: sound.range(),
            }),
            mover: humming.mover,
        }
    }

    fn of_area(area: &'a SoundArea) -> Option<Self> {
        Some(Self {
            number: None,
            name: area.sound()?,
            volume: area.volume(),
            fade: area.fade(),
            place: None,
            mover: None,
        })
    }
}

impl Voice {
    fn new(wanted: &Wanted) -> Self {
        let mut voice = Self {
            number: wanted.number,
            name: wanted.name.into(),
            volume: Slide::default(),
            fade: wanted.fade,
            place: wanted.place,
            range: Slide::at(wanted.place.map_or(0.0, |place| place.range)),
            mover: wanted.mover,
            is_wanted: true,
            playing: None,
            told: 0.0,
            began: None,
        };
        voice.volume.aim(wanted.volume, wanted.fade);
        // Without a fade, it is loud at once.
        voice.volume.pass(0.0);
        voice
    }

    fn is(&self, wanted: &Wanted) -> bool {
        self.number == wanted.number && self.name == wanted.name
    }

    /// `now` is what has its number, which can be another sound by now.
    fn follow(&mut self, now: Option<Wanted>) {
        if let Some(now) = &now {
            self.mover = now.mover;
            if let (Some(place), Some(now)) = (&mut self.place, now.place) {
                place.position = now.position;
            }
        }
        let now = now.filter(|now| self.is(now));
        self.is_wanted = now.is_some();
        self.fade = now.map_or(self.fade, |now| now.fade);
        if let Some(place) = now.and_then(|now| now.place) {
            self.range.aim(place.range, self.fade);
        }
        let volume = now.map_or(0.0, |now| now.volume);
        self.volume.aim(volume, self.fade);
    }

    fn pass(&mut self, seconds: f32) {
        self.volume.pass(seconds);
        self.range.pass(seconds);
    }

    fn stop(self, audio: &mut dyn Audio) {
        if let Some(playing) = self.playing {
            audio.stop(playing.id);
        }
    }

    /// Begins or ends it, or changes how it is heard.
    fn play(
        &mut self,
        audio: &mut dyn Audio,
        find: Find,
        around: &Around,
        passed: f32,
    ) -> Result<(), AudioError> {
        let is_resized = match &mut self.place {
            Some(place) => mem::replace(&mut place.range, self.range.now) != self.range.now,
            None => false,
        };
        self.playing
            .take_if(|playing| !audio.is_playing(playing.id));
        let beyond = self.playing.as_ref().map_or(0.0, |_| BEYOND);
        let is_near = self.place.is_none_or(|place| {
            let distance = place.position.distance(around.ear);
            distance < place.range + beyond
        });
        if self.volume.is_silent() || !is_near {
            if let Some(playing) = self.playing.take() {
                audio.stop(playing.id);
            }
            return Ok(());
        }
        let Some(playing) = &mut self.playing else {
            return self.begin(audio, find, around);
        };
        if self.told != self.volume.now {
            self.told = self.volume.now;
            audio.change_volume(playing.id, self.told);
        }
        if let Some(Place { position, range }) = self.place {
            if is_resized {
                audio.change_range(playing.id, range);
            }
            if playing.position != position {
                playing.position = position;
                audio.move_to(playing.id, position);
            }
            playing.mover = self.mover;
            playing.follow_walls(audio, around.physics, around.ear, passed);
        }
        Ok(())
    }

    fn begin(
        &mut self,
        audio: &mut dyn Audio,
        find: Find,
        around: &Around,
    ) -> Result<(), AudioError> {
        let is_early = |began| around.now.saturating_sub(began) < AGAIN;
        if self.began.is_some_and(is_early) {
            return Ok(());
        }
        self.began = Some(around.now);
        let Some(sound) = find(audio, &self.name)? else {
            return Ok(());
        };
        self.told = self.volume.now;
        let position = self.place.map_or(around.ear, |place| place.position);
        let wall = self.place.is_some()
            && is_behind_wall(around.physics, around.ear, position, self.mover);
        let muffled = f32::from(u8::from(wall));
        let id = audio.play(&Play {
            sound,
            place: self.place,
            volume: self.told,
            group: Group::Effects,
            priority: PRIORITY,
            repeat: true,
            muffled,
        })?;
        self.playing = Some(Playing {
            id,
            position,
            mover: self.mover,
            muffled,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sounds::Sounds;
    use assets::{Assets, Importers};
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    const FRAME: Duration = Duration::from_millis(125);

    /// What plays in an audio system that only remembers.
    #[derive(Default)]
    struct Playings {
        sounds: u32,
        begun: u64,
        playing: BTreeMap<u64, Play>,
        held: Vec<u64>,
        echo: f32,
    }

    #[derive(Clone, Default)]
    struct Recorder(Arc<Mutex<Playings>>);

    impl Audio for Recorder {
        fn create_sound(&mut self, _: &SoundData) -> Result<SoundId, AudioError> {
            let mut all = self.0.lock().unwrap();
            all.sounds += 1;
            Ok(SoundId(all.sounds))
        }
        fn destroy_sound(&mut self, id: SoundId) {
            let mut all = self.0.lock().unwrap();
            all.playing.retain(|_, play| play.sound != id);
        }
        fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
            let mut all = self.0.lock().unwrap();
            assert!(play.repeat && play.group == Group::Effects);
            all.begun += 1;
            let id = all.begun;
            all.playing.insert(id, *play);
            Ok(PlayingId(id))
        }
        fn stop(&mut self, id: PlayingId) {
            self.0.lock().unwrap().playing.remove(&id.0);
        }
        fn is_playing(&self, id: PlayingId) -> bool {
            self.0.lock().unwrap().playing.contains_key(&id.0)
        }
        fn move_to(&mut self, id: PlayingId, position: Vec3) {
            let mut all = self.0.lock().unwrap();
            let play = all.playing.get_mut(&id.0).unwrap();
            play.place.as_mut().unwrap().position = position;
        }
        fn muffle(&mut self, id: PlayingId, muffled: f32) {
            let mut all = self.0.lock().unwrap();
            all.playing.get_mut(&id.0).unwrap().muffled = muffled;
        }
        fn change_volume(&mut self, id: PlayingId, volume: f32) {
            let mut all = self.0.lock().unwrap();
            all.playing.get_mut(&id.0).unwrap().volume = volume;
        }
        fn change_range(&mut self, id: PlayingId, range: f32) {
            let mut all = self.0.lock().unwrap();
            let play = all.playing.get_mut(&id.0).unwrap();
            play.place.as_mut().unwrap().range = range;
        }
        fn hold(&mut self, id: PlayingId, is_held: bool) {
            let held = &mut self.0.lock().unwrap().held;
            held.retain(|held| *held != id.0);
            held.extend(is_held.then_some(id.0));
        }
        fn play_stream(
            &mut self,
            _: Box<dyn Stream>,
            _: Group,
            _: bool,
        ) -> Result<PlayingId, AudioError> {
            unreachable!("there is no music")
        }
        fn set_listener(&mut self, _: Listener) {}
        fn set_echo(&mut self, echo: f32) {
            self.0.lock().unwrap().echo = echo;
        }
        fn set_volume(&mut self, _: Group, _: f32) {}
    }

    /// A player in a map with a wall, which is a mover.
    struct Player {
        sounds: Sounds,
        recorder: Recorder,
        assets: Assets,
        physics: Box<dyn Physics>,
        now: Duration,
        ear: Vec3,
        /// One whose place is not a number has no known place.
        humming: Vec<(u32, OngoingSound, Vec3, Option<usize>)>,
        areas: Vec<(u32, SoundArea)>,
    }

    impl Player {
        fn new() -> Self {
            let map = b"isotope-map 1
spawn at 0 0 0
entity door name door
box min 50 -9 -9 max 51 9 9 texture a entity door";
            let map = map_text::parse(map).unwrap();
            let assets = Assets::new(vec![], Importers::default(), None);
            let recorder = Recorder::default();
            let audio = Box::new(recorder.clone());
            Self {
                sounds: Sounds::new(audio, MusicFormats::default(), &assets).unwrap(),
                recorder,
                assets,
                physics: (physics_classic::BACKEND.create)(&map),
                // The program ran before this game.
                now: Duration::from_secs(1000),
                ear: Vec3::ZERO,
                humming: Vec::new(),
                areas: Vec::new(),
            }
        }

        fn frame(&mut self) {
            let physics = self.physics.as_ref();
            let humming = self.humming.iter();
            let humming: Vec<_> = humming
                .map(|(number, sound, place, mover)| Humming {
                    number: *number,
                    sound,
                    place: place.is_finite().then_some(*place),
                    mover: *mover,
                })
                .collect();
            self.sounds.listen(self.ear, 0.0, physics, self.now);
            self.sounds
                .go_on(physics, &self.assets, &humming, &self.areas)
                .unwrap();
            self.now += FRAME;
        }

        /// The volumes of all that plays after so many frames, in the order they began.
        fn hear(&mut self, frames: u32) -> Vec<f32> {
            (0..frames).for_each(|_| self.frame());
            let playing = &self.recorder.0.lock().unwrap().playing;
            playing.values().map(|play| play.volume).collect()
        }

        fn only(&self) -> Play {
            let all = self.recorder.0.lock().unwrap();
            assert_eq!(all.playing.len(), 1);
            *all.playing.values().next().unwrap()
        }

        fn begun(&self) -> u64 {
            self.recorder.0.lock().unwrap().begun
        }

        fn echo(&self) -> f32 {
            self.recorder.0.lock().unwrap().echo
        }
    }

    fn sound(name: &str, volume: f32, fade: f32) -> OngoingSound {
        OngoingSound::new(name, 20.0, volume, fade).unwrap()
    }

    fn area(size: f32, sound: Option<&str>, volume: f32, echo: f32, fade: f32) -> SoundArea {
        let corners = [Vec3::splat(-1.0), Vec3::splat(size)];
        SoundArea::new(corners, sound, volume, echo, fade).unwrap()
    }

    #[test]
    fn a_value_slides_evenly_also_from_the_middle_of_its_way() {
        let mut slide = Slide::default();
        slide.aim(1.0, 2.0);
        slide.pass(0.5);
        assert_eq!(slide.now, 0.25);
        // Hearing the same again changes nothing.
        slide.aim(1.0, 2.0);
        slide.pass(1.0);
        assert_eq!(slide.now, 0.75);
        slide.aim(0.25, 1.0);
        slide.pass(0.5);
        assert_eq!(slide.now, 0.5);
        slide.pass(9.0);
        assert_eq!((slide.now, slide.left), (0.25, 0.0));
        slide.aim(1.0, 0.0);
        slide.pass(0.0);
        assert_eq!(slide.now, 1.0);
    }

    #[test]
    fn the_smallest_area_around_the_ears_counts_and_then_the_first() {
        let of = |size| area(size, None, 1.0, size / 10.0, 0.0);
        let areas = [(4, of(9.0)), (7, of(3.0)), (2, of(3.0)), (1, of(1.0))];
        let at = |x| {
            let found = area_at(&areas, Vec3::new(x, 0.0, 0.0))?;
            areas.iter().find(|(_, area)| std::ptr::eq(area, found))
        };
        let number = |x| at(x).map(|(number, _)| *number);
        assert_eq!(number(0.5), Some(1));
        assert_eq!(number(2.0), Some(2));
        assert_eq!(number(5.0), Some(4));
        assert_eq!(number(9.5), None);
        assert_eq!(number(f32::NAN), None);
    }

    #[test]
    fn a_sound_begins_once_and_changes_its_volume_without_a_restart() {
        let mut player = Player::new();
        player.humming = vec![(1, sound("hum", 1.0, 1.0), Vec3::X, None)];
        // It fades in, although the program has run for long.
        assert_eq!(player.hear(1), [0.0]);
        assert_eq!(player.hear(4), [0.5]);
        assert_eq!(player.hear(10), [1.0]);
        player.humming[0].1 = sound("hum", 0.5, 0.5);
        assert_eq!(player.hear(2), [0.75]);
        assert_eq!(player.hear(8), [0.5]);
        assert_eq!(player.only().priority, PRIORITY);
        player.humming.clear();
        assert_eq!(player.hear(2), [0.25]);
        assert_eq!(player.hear(2), [0.0; 0]);
        assert_eq!(player.begun(), 1);
    }

    #[test]
    fn another_file_under_the_same_number_fades_in_while_the_old_one_fades_out() {
        let mut player = Player::new();
        player.humming = vec![(1, sound("slow", 1.0, 1.0), Vec3::X, None)];
        player.hear(10);
        player.humming[0].1 = sound("fast", 1.0, 1.0);
        player.frame();
        player.humming[0].2 = Vec3::Y;
        // The old one began to fade a frame earlier than the new one was there.
        assert_eq!(player.hear(1), [0.75, 0.125]);
        let all = player.recorder.0.lock().unwrap().playing.clone();
        assert!(
            all.values()
                .all(|play| play.place.unwrap().position == Vec3::Y)
        );
        // Back again, the old one goes on from where it is.
        player.humming[0].1 = sound("slow", 1.0, 1.0);
        assert_eq!(player.hear(10), [1.0]);
        assert_eq!(player.begun(), 2);
    }

    #[test]
    fn a_sound_plays_only_near_its_range_and_moves() {
        let mut player = Player::new();
        player.humming = vec![(1, sound("hum", 1.0, 0.0), Vec3::X * 21.0, None)];
        assert_eq!(player.hear(3), [0.0; 0]);
        player.humming[0].2 = Vec3::X * 19.0;
        assert_eq!(player.hear(1), [1.0]);
        player.humming[0].2 = Vec3::X * 21.0;
        assert_eq!(player.hear(1), [1.0]);
        assert_eq!(player.only().place.unwrap().position, Vec3::X * 21.0);
        player.humming[0].2 = Vec3::X * 23.0;
        assert_eq!(player.hear(1), [0.0; 0]);
        player.humming[0] = (1, sound("hum", 0.0, 0.0), Vec3::X, None);
        assert_eq!(player.hear(9), [0.0; 0], "what is silent needs no voice");
        assert_eq!(player.begun(), 1);
    }

    #[test]
    fn a_sound_stays_where_it_was_while_nobody_knows_its_place() {
        let mut player = Player::new();
        let hum = |place| vec![(1, sound("hum", 1.0, 0.0), place, None)];
        player.humming = hum(Vec3::NAN);
        assert!(player.hear(1).is_empty());
        player.humming = hum(Vec3::X);
        assert_eq!(player.hear(1), [1.0]);
        player.humming = hum(Vec3::NAN);
        assert_eq!(player.hear(2), [1.0]);
        assert_eq!(player.only().place.unwrap().position, Vec3::X);
        player.humming = hum(Vec3::Y);
        assert_eq!(player.hear(1), [1.0]);
        assert_eq!(player.only().place.unwrap().position, Vec3::Y);
        assert_eq!(player.begun(), 1);
    }

    #[test]
    fn another_distance_is_heard_without_a_restart() {
        let mut player = Player::new();
        let hum = |range| OngoingSound::new("hum", range, 1.0, 1.0).unwrap();
        player.humming = vec![(1, hum(20.0), Vec3::X * 15.0, None)];
        player.hear(10);
        player.humming[0].1 = hum(40.0);
        player.hear(4);
        assert_eq!(player.only().place.unwrap().range, 30.0);
        player.hear(4);
        assert_eq!(player.only().place.unwrap().range, 40.0);
        assert_eq!(player.begun(), 1);
        // It ends only once it can't be heard any more.
        player.humming[0].1 = hum(10.0);
        assert_eq!(player.hear(5), [1.0]);
        assert_eq!(player.hear(3), [0.0; 0]);
    }

    #[test]
    fn a_wall_muffles_a_sound_but_not_its_own_mover() {
        let mut player = Player::new();
        player.ear = Vec3::X * 45.0;
        let inside = Vec3::new(53.0, 0.0, 0.0);
        player.humming = vec![(1, sound("hum", 1.0, 0.0), inside, None)];
        player.frame();
        assert_eq!(player.only().muffled, 1.0);
        player.humming[0].3 = Some(0);
        player.frame();
        let muffled = player.only().muffled;
        assert!(muffled > 0.0 && muffled < 1.0, "{muffled}");
        player.hear(3);
        assert_eq!(player.only().muffled, 0.0);
    }

    #[test]
    fn what_was_dropped_begins_again_after_a_while() {
        let mut player = Player::new();
        player.humming = vec![(1, sound("hum", 1.0, 0.0), Vec3::X, None)];
        for _ in 0..16 {
            player.frame();
            player.recorder.0.lock().unwrap().playing.clear();
        }
        assert_eq!(player.begun(), 2);
    }

    #[test]
    fn areas_fade_into_each_other_with_their_echo() {
        let mut player = Player::new();
        player.areas = vec![
            (1, area(50.0, Some("wind"), 1.0, 0.0, 2.0)),
            (2, area(5.0, Some("drip"), 0.5, 0.8, 1.0)),
            (3, area(2.0, Some("drip"), 1.0, 0.8, 1.0)),
        ];
        player.ear = Vec3::X * 20.0;
        assert_eq!(player.hear(17), [1.0]);
        assert_eq!(player.only().place, None);
        player.ear = Vec3::X * 4.0;
        player.frame();
        // The echo takes as long as the area that it belongs to.
        assert_eq!(player.hear(4), [0.6875, 0.25]);
        assert!((player.echo() - 0.5).abs() < 1e-6, "{}", player.echo());
        assert_eq!(player.hear(12), [0.5]);
        assert!((player.echo() - 0.8).abs() < 1e-6);
        // The same sound goes on.
        player.ear = Vec3::ZERO;
        assert_eq!(player.hear(8), [1.0]);
        assert_eq!(player.begun(), 2);
        // Nowhere, in the last area's time.
        player.ear = Vec3::X * 60.0;
        assert_eq!(player.hear(4), [0.5]);
        assert!((player.echo() - 0.4).abs() < 1e-6);
        assert_eq!(player.hear(4), [0.0; 0]);
        assert_eq!(player.echo(), 0.0);
    }

    #[test]
    fn a_pause_holds_everything_and_the_end_ends_it() {
        let mut player = Player::new();
        player.humming = vec![(1, sound("hum", 1.0, 1.0), Vec3::X, None)];
        player.areas = vec![(2, area(5.0, Some("wind"), 1.0, 0.5, 0.0))];
        assert_eq!(player.hear(5), [0.5, 1.0]);
        player.sounds.pause(true);
        assert_eq!(player.recorder.0.lock().unwrap().held, [1, 2]);
        player.humming.clear();
        let now = player.now;
        assert_eq!(player.hear(3), [0.5, 1.0]);
        player.now = now;
        player.sounds.pause(false);
        assert!(player.recorder.0.lock().unwrap().held.is_empty());
        player.sounds.end_game();
        assert_eq!(player.hear(0), [0.0; 0]);
        assert_eq!(player.echo(), 0.0);
    }

    #[test]
    fn a_hostile_server_gets_only_so_many_voices() {
        let mut player = Player::new();
        for i in 0..400 {
            let name = format!("s{i}");
            player.humming = vec![(1, sound(&name, 1.0, 60.0), Vec3::X, None)];
            assert!(player.hear(1).len() <= MAX_VOICES);
        }
    }
}
