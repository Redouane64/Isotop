// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players hear in `examples/test-level` when somebody closes the gate.

use assets::{Assets, Cache, Folder};
use audio_api::*;
use audio_mixer::Mixer;
use game_client::session::Session;
use game_client::{Client, Config};
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::local_server;
use net_api::Transport;
use net_memory::{Endpoint, Network};
use physics_api::Command;
use platform_api::{Event, MouseButton, Platform, WindowOptions};
use platform_test::Scripted;
use std::f32::consts::FRAC_PI_2;
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/test-level");
const MAP: &[u8] = include_bytes!("../../../examples/test-level/maps/start.map");
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// The middle of the gate while it is open, and how far it goes.
const GATE: Vec3 = vec3(-14.4, 0.0, 4.55);
const GATE_WAY: Vec3 = vec3(0.0, 0.0, -3.05);
/// In the control room, far from the gate.
const BUTTON: Vec3 = vec3(14.61, 5.35, 4.45);
const PRESSER: usize = 3;

/// Writes down what is played, and mixes what comes from the gate.
struct Recording {
    mixer: Mixer,
    /// The length of the sound, and where it was.
    played: Vec<(usize, Vec3)>,
    lengths: Vec<usize>,
    /// How loud the gate was in the left and right ear, added up.
    loudness: [f64; 2],
}

struct Recorder(Arc<Mutex<Recording>>);

impl Audio for Recorder {
    fn create_sound(&mut self, data: &SoundData) -> Result<SoundId, AudioError> {
        let mut recording = self.0.lock().unwrap();
        recording.lengths.push(data.samples.len());
        recording.mixer.create_sound(data)
    }
    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        let mut recording = self.0.lock().unwrap();
        let position = play.place.unwrap().position;
        // The mixer counts sounds from 1.
        let length = recording.lengths[play.sound.0 as usize - 1];
        recording.played.push((length, position));
        match position.truncate().distance(GATE.truncate()) < 0.01 {
            true => recording.mixer.play(play),
            false => Ok(PlayingId(0)),
        }
    }
    /// The game calls this once a frame, so a frame's time passes here.
    fn set_listener(&mut self, listener: Listener) {
        let mut recording = self.0.lock().unwrap();
        recording.mixer.set_listener(listener);
        let mut samples = [[0.0; 2]; 48_000 / TICKS_PER_SECOND as usize];
        recording.mixer.mix(&mut samples);
        for (ear, sum) in recording.loudness.iter_mut().enumerate() {
            *sum += samples
                .iter()
                .map(|s| f64::from(s[ear]).powi(2))
                .sum::<f64>();
        }
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn stop(&mut self, _: PlayingId) {}
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn move_to(&mut self, _: PlayingId, _: Vec3) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

/// Once connected, loses every third packet, and delivers the others twice and
/// out of order.
struct Unreliable {
    inner: Endpoint,
    waiting: Vec<(Vec<u8>, SocketAddr)>,
    received: usize,
    delivered: usize,
}

impl Unreliable {
    fn new(inner: Endpoint) -> Self {
        Self {
            inner,
            waiting: Vec::new(),
            received: 0,
            delivered: 0,
        }
    }
}

impl Transport for Unreliable {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        self.inner.send(to, packet)
    }
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        while let Some((size, from)) = self.inner.receive(buffer)? {
            self.received += 1;
            if self.received <= 10 {
                return Ok(Some((size, from)));
            }
            if !self.received.is_multiple_of(3) {
                let packet = (buffer[..size].to_vec(), from);
                self.waiting.extend([packet.clone(), packet]);
            }
        }
        // A few always stay behind, to arrive after newer ones.
        if self.waiting.len() <= 4 {
            return Ok(None);
        }
        self.delivered += 1;
        let next = self.delivered * 7 % self.waiting.len();
        let (packet, from) = self.waiting.remove(next);
        buffer[..packet.len()].copy_from_slice(&packet);
        Ok(Some((packet.len(), from)))
    }
    fn address(&self) -> io::Result<SocketAddr> {
        Transport::address(&self.inner)
    }
}

/// The server and the players without ears.
struct Others {
    network: Network,
    server: Server,
    address: SocketAddr,
    players: Vec<Session>,
    now: Duration,
    /// Ticks since the presser reached the button.
    pressing: u32,
}

impl Others {
    fn join(&mut self) {
        let load_map = |_: &str| Ok((map_text::parse(MAP).unwrap(), 1));
        let transport = Box::new(self.network.endpoint());
        let physics = physics_classic::BACKEND;
        let session = Session::new(transport, self.address, physics, Box::new(load_map));
        self.players.push(session.unwrap());
    }

    fn step(&mut self) {
        self.now += TICK;
        self.network.advance(TICK);
        self.server.update(self.now);
        let last = self.players.len().wrapping_sub(1);
        for (i, player) in self.players.iter_mut().enumerate() {
            let command = match player.player() {
                // The last one to join starts in the control room.
                Some(state) if i == last && state.position.z > 3.0 => {
                    close_the_gate(state.position, &mut self.pressing)
                }
                _ => Command::default(),
            };
            player.update(self.now, command).unwrap();
        }
    }
}

/// Walks to the button beside the window, and presses it once.
fn close_the_gate(at: Vec3, pressing: &mut u32) -> Command {
    let way = vec3(15.6, 5.3, 3.2) - at;
    if *pressing == 0 && way.truncate().length() > 0.25 {
        return Command {
            forward: 60,
            yaw: way.y.atan2(way.x),
            ..Default::default()
        };
    }
    *pressing += 1;
    let way = BUTTON - (at + Vec3::Z * 1.63);
    Command {
        yaw: way.y.atan2(way.x),
        pitch: way.z.atan2(way.truncate().length()),
        use_key: (20..26).contains(pressing),
        ..Default::default()
    }
}

/// Plays until the gate is closed. The player who listens is the one who joins
/// as number `listener`, which decides where they start, and turns left by an angle.
fn listen(listener: usize, turn: f32, assets: Assets) -> Recording {
    listen_through(listener, turn, assets, 1, |endpoint| Box::new(endpoint))
}

/// The same with this many ticks in a frame, and another connection.
fn listen_through(
    listener: usize,
    turn: f32,
    assets: Assets,
    ticks: u32,
    connect: fn(Endpoint) -> Box<dyn Transport>,
) -> Recording {
    let map = || (map_text::parse(MAP).unwrap(), 1);
    let network = Network::default();
    let physics = physics_classic::BACKEND;
    let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
    let types = registry.take().unwrap();
    let (server, address) = local_server(&network, physics, types, "test", map(), 4).unwrap();
    let mut others = Others {
        network,
        server,
        address,
        players: Vec::new(),
        now: Duration::ZERO,
        pressing: 0,
    };
    for _ in 0..listener {
        others.join();
        (0..10).for_each(|_| others.step());
    }
    let recording = Arc::new(Mutex::new(Recording {
        mixer: Mixer::new(48_000).unwrap(),
        played: Vec::new(),
        lengths: Vec::new(),
        loudness: [0.0; 2],
    }));
    let mut frame = 0;
    let mut client = Client::new(Config {
        transport: connect(others.network.endpoint()),
        server: address,
        physics,
        load_map: Box::new(move |_| Ok(map())),
        assets,
        open_renderer: Box::new(render_soft::BACKEND.create),
        audio: Box::new(Recorder(recording.clone())),
        companion: Some(Box::new(move |now| {
            // Time stands still while the map loads.
            while now >= TICK * frame {
                frame += 1;
                if frame % 10 == 0 && others.players.len() < PRESSER {
                    others.join();
                }
                others.step();
            }
        })),
        mouse_sensitivity: 1.0,
    })
    .unwrap();
    let click = Event::MouseButton {
        button: MouseButton::Left,
        pressed: true,
    };
    let dx = -turn.to_degrees() / 0.022;
    let platform = Scripted {
        frame_time: TICK * ticks,
        frames: 420 / ticks,
        events: vec![(20, click), (21, Event::MouseMoved { dx, dy: 0.0 })],
        scale: 1.0,
    };
    let window = WindowOptions {
        title: String::new(),
        width: 32,
        height: 18,
    };
    Box::new(platform).run(window, &mut client).unwrap();
    drop(client);
    Arc::into_inner(recording).unwrap().into_inner().unwrap()
}

/// The cache keeps the light of the map from one game to the next.
fn project(cache: &Path) -> Assets {
    let mut registry = modules::assemble(&[&sound_wav::WavModule]).unwrap();
    let cache = Cache::open(cache).unwrap();
    let folder = Folder::open(Path::new(FOLDER)).unwrap();
    Assets::new(
        vec![Box::new(folder)],
        registry.take().unwrap(),
        Some(cache),
    )
}

#[test]
fn the_gate_is_heard_where_it_is() {
    let cache = std::env::temp_dir().join(format!("isotope-gate-{}", std::process::id()));
    // In the bunker, first with the gate ahead and then on the right.
    let ahead = listen(0, 0.0, project(&cache));
    let [_, start, stop, button] = ahead.lengths[..] else {
        panic!("{:?}", ahead.lengths);
    };
    let near = |place: Vec3| {
        let found = ahead
            .played
            .iter()
            .filter(|(_, at)| at.distance(place) < 0.15);
        found.map(|(length, _)| *length).collect::<Vec<_>>()
    };
    assert_eq!(near(BUTTON), [button]);
    assert_eq!(near(GATE), [start]);
    assert_eq!(near(GATE + GATE_WAY), [stop]);
    let [left, right] = ahead.loudness;
    assert!(
        left > 1.0 && (left / right - 1.0).abs() < 0.1,
        "{left} {right}"
    );

    let [left, right] = listen(0, FRAC_PI_2, project(&cache)).loudness;
    assert!(right > 10.0 * left, "{left} {right}");

    // From the pump room it is quieter, and at the other end of the yard silent.
    let quiet: f64 = listen(2, 0.0, project(&cache)).loudness.iter().sum();
    let loud: f64 = ahead.loudness.iter().sum();
    assert!(quiet > 0.0 && quiet < loud / 2.0, "{quiet} {loud}");
    let far = listen(1, 0.0, project(&cache));
    assert_eq!(far.loudness, [0.0; 2]);
    std::fs::remove_dir_all(cache).unwrap();
    // It was not because nothing happened.
    let gate = |(length, at): &&(usize, Vec3)| *length == start && at.distance(GATE) < 0.15;
    assert_eq!(far.played.iter().filter(gate).count(), 1);
}

#[test]
fn everything_is_heard_once_through_a_bad_connection_and_in_few_frames() {
    let cache = std::env::temp_dir().join(format!("isotope-bad-{}", std::process::id()));
    for ticks in [1, 10] {
        let heard = listen_through(0, 0.0, project(&cache), ticks, |endpoint| {
            Box::new(Unreliable::new(endpoint))
        });
        let [_, start, stop, button] = heard.lengths[..] else {
            panic!("{:?}", heard.lengths);
        };
        let at = |place: Vec3| {
            let near = heard.played.iter();
            let near = near.filter(|(_, at)| at.truncate().distance(place.truncate()) < 0.15);
            near.map(|(length, _)| *length).collect::<Vec<_>>()
        };
        assert_eq!(at(BUTTON), [button], "{ticks} ticks in a frame");
        assert_eq!(at(GATE), [start, stop], "{ticks} ticks in a frame");
    }
    std::fs::remove_dir_all(cache).unwrap();
}

#[test]
fn without_sound_files_the_game_runs_on_in_silence() {
    let nothing = Assets::new(Vec::new(), Default::default(), None);
    let recording = listen(0, 0.0, nothing);
    assert_eq!(recording.lengths[1..], [1, 1, 1]);
    assert!(!recording.played.is_empty());
    assert_eq!(recording.loudness, [0.0; 2]);
}
