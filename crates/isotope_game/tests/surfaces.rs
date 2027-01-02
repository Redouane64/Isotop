// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a project plays on some surfaces instead of the usual sounds.

use assets::{Assets, Error, Folder, Name, Source, Stamp};
use audio_api::*;
use game_client::session::{Contact, Session};
use game_client::{Client, Config, Connection};
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use physics_api::Command;
use platform_api::{Event, Key, Platform, WindowOptions};
use platform_test::Scripted;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use world::{EntityType, EntityTypes, Sound};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// Both players run along X: first over steel, then over planks, and then through
/// shallow water that lies over steel.
const MAP: &[u8] = b"isotope-map 1
spawn at -12 0 0
spawn at -12 4 0
box min -20 -9 -1 max 0 9 0 texture steel
box min 0 -9 -1 max 8 9 0 texture planks
box min 8 -9 -1 max 60 9 0 texture steel
water min 8 -9 0 max 60 9 0.3 texture water
entity gun";
/// Where shots hit.
const HIT: Vec3 = vec3(-12.0, 2.0, 1.0);

/// Samples of each sound, to know it by.
const USUAL: usize = 100;
const ON_METAL: usize = 200;
const IN_WATER: usize = 300;
const SHOT: usize = 400;
const SHOT_ON_METAL: usize = 500;

fn wav(samples: usize) -> Vec<u8> {
    let bytes = 2 * samples as u32;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend([1u16, 1].map(u16::to_le_bytes).concat());
    file.extend([8000u32, 16_000].map(u32::to_le_bytes).concat());
    file.extend([2u16, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    file.resize(file.len() + bytes as usize, 0);
    file
}

/// The files of a project.
struct Files(Vec<(&'static str, Vec<u8>)>);

impl Source for Files {
    fn read(&self, name: &Name, _: usize) -> Result<Vec<u8>, Error> {
        let mut files = self.0.iter();
        let file = files.find(|(file, _)| *file == name.as_str());
        file.map(|(_, bytes)| bytes.clone()).ok_or(Error::Missing)
    }

    fn stamp(&self, _: &Name) -> Option<Stamp> {
        None
    }
}

/// `surfaces` are the files of that folder. The player model is that of the other tests.
fn assets(surfaces: &[(&'static str, &str)]) -> Assets {
    let animations = "[moves.run]
        events = [{ at = 0.0, sound = \"step\" }, { at = 0.3, sound = \"step\" }]";
    let mut files = vec![
        ("models/player.animations.toml", animations.into()),
        (
            "materials/steel.toml",
            b"texture = 'metal'\nsurface = 'metal'".to_vec(),
        ),
        ("sounds/step.wav", wav(USUAL)),
        ("sounds/step-metal.wav", wav(ON_METAL)),
        ("sounds/splash.wav", wav(IN_WATER)),
        ("sounds/hit.wav", wav(SHOT)),
        ("sounds/clang.wav", wav(SHOT_ON_METAL)),
    ];
    let surfaces = surfaces.iter();
    files.extend(surfaces.map(|(name, text)| (*name, text.as_bytes().to_vec())));
    let others = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-files");
    let others = Folder::open(Path::new(others)).unwrap();
    let importers = modules::assemble(MODULES).unwrap().take().unwrap();
    Assets::new(
        vec![Box::new(Files(files)), Box::new(others)],
        importers,
        None,
    )
}

/// Every sound that was played: how long it is, and where.
#[derive(Default)]
struct Recording {
    lengths: Vec<usize>,
    played: Vec<(usize, Vec3)>,
}

struct Recorder(Arc<Mutex<Recording>>);

impl Audio for Recorder {
    fn create_sound(&mut self, data: &SoundData) -> Result<SoundId, AudioError> {
        let lengths = &mut self.0.lock().unwrap().lengths;
        lengths.push(data.samples.len());
        Ok(SoundId(lengths.len() as u32 - 1))
    }
    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        let mut recording = self.0.lock().unwrap();
        let length = recording.lengths[play.sound.0 as usize];
        let place = play.place.unwrap().position;
        recording.played.push((length, place));
        Ok(PlayingId(0))
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn stop(&mut self, _: PlayingId) {}
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn move_to(&mut self, _: PlayingId, _: Vec3) {}
    fn muffle(&mut self, _: PlayingId, _: f32) {}
    fn change_volume(&mut self, _: PlayingId, _: f32) {}
    fn play_stream(
        &mut self,
        _: Box<dyn Stream>,
        _: Group,
        _: bool,
    ) -> Result<PlayingId, AudioError> {
        Ok(PlayingId(0))
    }
    fn set_listener(&mut self, _: Listener) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

/// Hits steel, planks and nothing in particular every second, each 1 m higher.
fn gun() -> EntityType {
    EntityType::new("gun", "").logic(|world, _| {
        if world.steps() % 60 == 30 {
            let hit = |up| Sound::new("hit", HIT + Vec3::Z * up, 200.0).unwrap();
            world.play_sound(hit(0.0).on("steel").unwrap());
            world.play_sound(hit(1.0).on("planks").unwrap());
            world.play_sound(hit(2.0));
        }
        Ok(())
    })
}

/// What a player hears who runs to the end, while another one runs beside them.
fn run(surfaces: &[(&'static str, &str)]) -> Vec<(usize, Vec3)> {
    let map = || (map_text::parse(MAP).unwrap(), 1);
    let network = Network::default();
    let physics = physics_classic::BACKEND;
    let mut types = EntityTypes::default();
    types.register(gun()).unwrap();
    let (mut server, address) = local_server(&network, physics, types, "test", map(), 2).unwrap();
    let recording = Arc::new(Mutex::new(Recording::default()));
    let assets = assets(surfaces);
    let animations = hitboxes::Player::load(&assets).look.animations.clone();
    let mut client = Client::new(Config {
        views: Default::default(),
        title: "Isotope".into(),
        physics,
        load_map: Box::new(move |_| Ok(map())),
        assets,
        open_renderer: Box::new(render_soft::BACKEND.create),
        audio: Box::new(Recorder(recording.clone())),
        music: Default::default(),
        settings: Default::default(),
        load_view_scripts: Box::new(|_| Default::default()),
        load_controls: Box::new(|_| Default::default()),
        load_menus: Box::new(Default::default),
        load_texts: Box::new(Default::default),
        start_menu: None,
        load_play: Box::new(|_| Default::default()),
        save_report: None,
        console: None,
        list_maps: Box::new(Vec::new),
        cameras: Default::default(),
    })
    .unwrap();
    let transport = Box::new(network.endpoint());
    let mut other = None;
    let mut last = Duration::ZERO;
    client
        .join(Connection {
            password: String::new(),
            contact: Contact::new(transport, address),
            companion: Some(Box::new(move |now| {
                network.advance(now.saturating_sub(last));
                last = now;
                server.update(now);
                // The second to join starts at the second spawn.
                if now > TICK * 30 {
                    let other = other.get_or_insert_with(|| {
                        let load = move |_: &str| Ok(map());
                        let transport = Box::new(network.endpoint());
                        let mut other =
                            Session::new(transport, address, physics, Box::new(load)).unwrap();
                        other.set_animations(animations.clone());
                        other
                    });
                    let forward = if now > TICK * 90 { 127 } else { 0 };
                    let command = Command {
                        forward,
                        ..Command::default()
                    };
                    other.update(now, command).unwrap();
                }
                server.next_tick()
            })),
            item_scripts: Default::default(),
        })
        .unwrap();
    let forward = Event::Key {
        key: Key::Letter('W'),
        pressed: true,
    };
    let platform = Scripted {
        frame_time: TICK,
        frames: 400,
        events: vec![(90, forward)],
        scale: 1.0,
    };
    let window = WindowOptions {
        title: String::new(),
        width: 32,
        height: 18,
        icon: None,
    };
    Box::new(platform).run(window, &mut client).unwrap();
    drop(client);
    Arc::into_inner(recording)
        .unwrap()
        .into_inner()
        .unwrap()
        .played
}

/// The steps of a player between two places on X, as the sounds without repetitions, and
/// how many there were.
fn steps(played: &[(usize, Vec3)], y: f32, from: f32, to: f32) -> (Vec<usize>, usize) {
    let here = |place: &Vec3| (place.y - y).abs() < 1.0 && place.z < 0.5;
    let here = played
        .iter()
        .filter(|(_, place)| here(place) && from < place.x && place.x < to);
    let mut sounds: Vec<usize> = here.map(|(length, _)| *length).collect();
    let count = sounds.len();
    sounds.sort();
    sounds.dedup();
    (sounds, count)
}

fn hits(played: &[(usize, Vec3)], up: f32) -> Vec<usize> {
    let here = played
        .iter()
        .filter(|(_, place)| place.distance(HIT + Vec3::Z * up) < 0.1);
    let mut sounds: Vec<usize> = here.map(|(length, _)| *length).collect();
    sounds.dedup();
    sounds
}

#[test]
fn steps_and_hits_sound_as_the_project_says_for_each_surface() {
    let played = run(&[
        (
            "surfaces/metal.toml",
            "[sounds]\nstep = 'step-metal'\nhit = 'clang'",
        ),
        ("surfaces/water.toml", "[sounds]\nstep = 'splash'"),
    ]);
    // The player who hears it all, and the other one. At the edges, others are shown
    // between two places.
    for y in [0.0, 4.0] {
        for (from, to, expected) in [
            (-12.0, -0.5, ON_METAL),
            (0.5, 7.5, USUAL),
            (8.5, 60.0, IN_WATER),
        ] {
            let (sounds, count) = steps(&played, y, from, to);
            assert_eq!(sounds, [expected], "{y} {from}: {played:?}");
            assert!(count > 1, "{y} {from}: {played:?}");
        }
    }
    assert_eq!(hits(&played, 0.0), [SHOT_ON_METAL]);
    assert_eq!(hits(&played, 1.0), [SHOT]);
    assert_eq!(hits(&played, 2.0), [SHOT]);
}

#[test]
fn without_a_file_or_with_a_mistake_in_it_the_usual_sounds_play() {
    for files in [
        &[][..],
        &[("surfaces/metal.toml", "[sounds]\nstep = '../a'")],
    ] {
        let played = run(files);
        for y in [0.0, 4.0] {
            let (sounds, count) = steps(&played, y, -12.0, 60.0);
            assert_eq!(sounds, [USUAL]);
            assert!(count > 5, "{played:?}");
        }
        assert_eq!(hits(&played, 0.0), [SHOT]);
    }
}
