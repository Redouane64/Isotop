// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player hears once a server tells of sounds that go on and of sound areas.

use assets::{Assets, Importers};
use audio_api::*;
use controls::PlayerControls;
use game_client::session::Contact;
use game_client::{Client, Config, Connection};
use game_shared::protocol::{Holder, SeenOngoing, ToClient};
use glam::Vec3;
use isotope_game::local_server;
use net_api::Transport;
use net_memory::{Endpoint, Network};
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use world::{OngoingSound, SoundArea};

/// The lift begins to rise when the player appears.
const MAP: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
entity door name lift move \"0 0 4\" speed 2 wait -1
box min 4 -1 0 max 6 1 1 texture a entity lift
entity trigger min \"-1 -1 0\" max \"1 1 2\" target lift";

/// Adds two packets for the client, as soon as it is in the game.
struct Teller {
    inner: Endpoint,
    server: SocketAddr,
    waiting: Vec<Vec<u8>>,
}

impl Transport for Teller {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        self.inner.send(to, packet)
    }
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        if let Some((size, from)) = self.inner.receive(buffer)? {
            if let Ok(ToClient::Welcome { session, .. }) = ToClient::decode(&buffer[..size]) {
                self.waiting = packets(session);
            }
            return Ok(Some((size, from)));
        }
        Ok(self.waiting.pop().map(|packet| {
            buffer[..packet.len()].copy_from_slice(&packet);
            (packet.len(), self.server)
        }))
    }
    fn address(&self) -> io::Result<SocketAddr> {
        Transport::address(&self.inner)
    }
}

fn packets(session: u64) -> Vec<Vec<u8>> {
    let tick = 1;
    let sounds = vec![SeenOngoing {
        number: 1,
        sound: OngoingSound::new("hum", 20.0, 0.5, 0.0).unwrap(),
        holder: Holder::Mover(0, Vec3::new(5.0, 0.0, 0.5)),
    }];
    let corners = [Vec3::splat(-9.0), Vec3::splat(9.0)];
    let hall = SoundArea::new(corners, Some("wind"), 0.25, 0.5, 0.0).unwrap();
    let packets = [
        ToClient::Ongoing {
            session,
            tick,
            sounds,
        },
        ToClient::SoundAreas {
            session,
            tick,
            areas: vec![(2, hall)],
        },
    ];
    packets.map(|packet| packet.encode()).to_vec()
}

#[derive(Default)]
struct Recording {
    /// Those that repeat.
    begun: Vec<Play>,
    heights: Vec<f32>,
    echoes: Vec<f32>,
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
        Ok(PlayingId(0))
    }
    fn stop(&mut self, _: PlayingId) {}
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
    let transport = Box::new(Teller {
        inner: network.endpoint(),
        server: address,
        waiting: Vec::new(),
    });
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
    let heights = &recording.heights;
    assert!(heights.is_sorted() && heights.len() > 60, "{heights:?}");
    assert!((heights.last().unwrap() - 4.5).abs() < 0.01, "{heights:?}");
    assert_eq!(recording.echoes, [0.5]);
}
