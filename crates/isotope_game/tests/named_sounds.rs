// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players hear when logic on the server plays a sound by its name.

use assets::{Assets, Folder};
use audio_api::*;
use game_client::{Client, Config};
use glam::Vec3;
use isotope_game::local_server;
use net_api::Network as _;
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use world::{EntityType, EntityTypes, Sound};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
const MAP: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture concrete
entity siren";
const HERE: Vec3 = Vec3::new(3.0, 0.0, 1.0);

/// The number of samples of every sound, and which were played and where.
#[derive(Default)]
struct Recording {
    lengths: Vec<usize>,
    played: Vec<(usize, Option<Place>)>,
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
        recording.played.push((length, play.place));
        Ok(PlayingId(0))
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn stop(&mut self, _: PlayingId) {}
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn move_to(&mut self, _: PlayingId, _: Vec3) {}
    fn set_listener(&mut self, _: Listener) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

#[test]
fn a_sound_by_name_is_played_from_its_file_once() {
    let mut types = EntityTypes::default();
    let siren = EntityType::new("siren", "Sounds every second").logic(|world, _| {
        if world.steps() % 60 == 59 {
            for name in ["button", "no-such-file"] {
                world.play_sound(Sound::new(name, HERE, 10.0).unwrap());
            }
        }
        Ok(())
    });
    types.register(siren).unwrap();

    let map = || (map_text::parse(MAP).unwrap(), 1);
    let network = net_memory::Network::default();
    let physics = physics_classic::BACKEND;
    let (mut server, address) = local_server(&network, physics, types, "test", map(), 1).unwrap();
    let any = ([127, 0, 0, 1], 0).into();
    let transport = network.open(any).unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/test-level");
    let folder = Folder::open(Path::new(folder)).unwrap();
    let mut registry = modules::assemble(&[&sound_wav::WavModule]).unwrap();
    let assets = Assets::new(vec![Box::new(folder)], registry.take().unwrap(), None);
    let recording = Arc::new(Mutex::new(Recording::default()));
    let mut client = Client::new(Config {
        transport,
        server: address,
        physics,
        load_map: Box::new(move |_| Ok(map())),
        assets,
        open_renderer: Box::new(render_soft::BACKEND.create),
        audio: Box::new(Recorder(recording.clone())),
        companion: Some(Box::new(move |now| {
            network.advance(TICK);
            server.update(now);
        })),
        mouse_sensitivity: 1.0,
        use_hint: true,
        cameras: Default::default(),
    })
    .unwrap();
    let platform = Scripted {
        frame_time: TICK,
        // Until shortly after the third second.
        frames: 200,
        events: vec![],
        scale: 1.0,
    };
    let window = WindowOptions {
        title: String::new(),
        width: 32,
        height: 18,
    };
    Box::new(platform).run(window, &mut client).unwrap();

    let recording = recording.lock().unwrap();
    // The game's own begin with the click, two for machines and that of buttons.
    let button = recording.lengths[3];
    // The server names it too, and that is read only once.
    let times = recording.lengths.iter().filter(|length| **length == button);
    assert_eq!(times.count(), 2);
    let place = Some(Place {
        position: HERE,
        range: 10.0,
    });
    let count = |length| {
        let played = recording.played.iter();
        played.filter(|played| **played == (length, place)).count()
    };
    // The first second may pass while the map loads.
    assert!((2..=3).contains(&count(button)), "{:?}", recording.played);
    assert_eq!(count(1), count(button), "without a file it is silent");
    assert_eq!(recording.played.len(), 2 * count(button));
}
