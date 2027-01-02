// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player hears of the sounds that go on and the sound areas of a map.

use assets::{Assets, Importers};
use audio_api::*;
use controls::PlayerControls;
use game_client::session::Contact;
use game_client::{Client, Config, Connection};
use glam::Vec3;
use isotope_game::local_server;
use net_memory::Network;
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The lift begins to rise when the player appears.
const MAP: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
entity door name lift move \"0 0 4\" speed 2 wait -1
box min 4 -1 0 max 6 1 1 texture a entity lift
entity sound_source name hum carrier lift sound hum volume 0.5 distance 20 fade 0
entity sound_area min \"-9 -9 -9\" max \"9 9 9\" sound wind volume 0.25 echo 0.5 fade 0
entity trigger min \"-1 -1 0\" max \"1 1 2\" target lift
entity trigger min \"-1 -1 0\" max \"1 1 2\" delay 3 target hum";

#[derive(Default)]
struct Recording {
    /// Those that repeat.
    begun: Vec<Play>,
    heights: Vec<f32>,
    echoes: Vec<f32>,
    stopped: Vec<PlayingId>,
}

struct Recorder(Arc<Mutex<Recording>>);

impl Audio for Recorder {
    fn create_sound(&mut self, _: &SoundData) -> Result<SoundId, AudioError> {
        Ok(SoundId(0))
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        self.0
            .lock()
            .unwrap()
            .begun
            .extend(play.repeat.then_some(*play));
        // Those with a place, and those without.
        Ok(PlayingId(play.place.is_some().into()))
    }
    fn stop(&mut self, id: PlayingId) {
        self.0.lock().unwrap().stopped.push(id);
    }
    fn is_playing(&self, _: PlayingId) -> bool {
        true
    }
    fn move_to(&mut self, _: PlayingId, position: Vec3) {
        self.0.lock().unwrap().heights.push(position.z);
    }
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
    fn set_echo(&mut self, echo: f32) {
        self.0.lock().unwrap().echoes.push(echo);
    }
    fn set_volume(&mut self, _: Group, _: f32) {}
}

#[test]
fn what_goes_on_plays_on_its_mover_and_in_its_area() {
    let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
    let types = registry.take().unwrap();
    let map = || (map_text::parse(MAP).unwrap(), 1);
    let network = Network::default();
    let physics = physics_classic::BACKEND;
    let (mut server, address) = local_server(&network, physics, types, "test", map(), 1).unwrap();
    let transport = Box::new(network.endpoint());
    let recording = Arc::new(Mutex::new(Recording::default()));
    let mut client = Client::new(Config {
        views: Default::default(),
        title: "Isotope".into(),
        physics,
        load_map: Box::new(move |_| Ok(map())),
        assets: Assets::new(vec![], Importers::default(), None),
        open_renderer: Box::new(render_soft::BACKEND.create),
        audio: Box::new(Recorder(recording.clone())),
        music: Default::default(),
        settings: Default::default(),
        load_view_scripts: Box::new(|_| Default::default()),
        load_controls: Box::new(|_| PlayerControls::default()),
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
    let connection = Connection {
        password: String::new(),
        contact: Contact::new(transport, address),
        companion: Some(Box::new(move |now| {
            server.update(now);
            server.next_tick()
        })),
        item_scripts: Default::default(),
    };
    client.join(connection).unwrap();
    let platform = Scripted {
        frame_time: Duration::from_secs(1) / 60,
        frames: 300,
        events: Vec::new(),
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

    let recording = Arc::into_inner(recording).unwrap().into_inner().unwrap();
    let begun: Vec<_> = recording
        .begun
        .iter()
        .map(|play| (play.volume, play.place.map(|place| place.range)))
        .collect();
    assert_eq!(begun, [(0.5, Some(20.0)), (0.25, None)]);
    // The second trigger turned it off, and the area went on.
    assert_eq!(recording.stopped, [PlayingId(1)]);
    let heights = &recording.heights;
    assert!(heights.is_sorted() && heights.len() > 60, "{heights:?}");
    assert!((heights.last().unwrap() - 4.5).abs() < 0.01, "{heights:?}");
    assert_eq!(recording.echoes, [0.5]);
}
