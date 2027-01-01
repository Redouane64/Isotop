// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Problems of a connection show up in what the server says about it, with the right values.

use game_server::{Config, Server};
use game_shared::health::{ADDED, Health, Kind, SECONDS};
use game_shared::protocol::*;
use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT};
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Command, Motion};
use std::net::SocketAddr;
use std::time::Duration;
use world::{EntityType, EntityTypes, Vec3};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
const SECOND: u32 = TICKS_PER_SECOND;
/// Something with a shape, and something that tells players a number.
const MAP: &str = "isotope-map 1
box min -9 -9 -1 max 9 9 0 texture a
spawn at 0 0 0 facing 0
box min 3 3 0 max 4 4 1 texture a entity crate
entity block name crate
entity score name red
";

fn map() -> Map {
    map_text::parse(MAP.as_bytes()).unwrap()
}

fn config(map: &Map) -> Config<'_> {
    let mut entity_types = EntityTypes::default();
    // Both are news at every tick.
    let score = EntityType::new("score", "")
        .state("points", 0.0, "")
        .shares("points")
        .logic(|world, id| {
            let points: f64 = world.get(id, "points")?;
            world.set(id, "points", points + 1.0)
        });
    entity_types.register(score).unwrap();
    let block = EntityType::new("block", "").logic(|world, id| {
        let place = Vec3::Z * (world.tick() % 100) as f32 / 100.0;
        if let Ok(body) = world.body_mut(id) {
            body.motion = Motion::still(place);
        }
        Ok(())
    });
    entity_types.register(block).unwrap();
    Config {
        map,
        map_name: "test".into(),
        map_checksum: 0,
        max_players: 2,
        entity_types,
    }
}

/// A server, and a player with this connection.
struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
    client: Endpoint,
    session: u64,
    /// The last snapshot that arrived.
    seen: u32,
    command: u32,
    /// Packets to the server.
    sent: u32,
    /// Packets from it, and their bytes as the network carries them.
    arrived: u32,
    bytes: usize,
    /// Of those, what is about the score and the block.
    types: [usize; 2],
    /// `sent` and `lost` of the last `Delays`, with `arrived` at that moment.
    told: Option<(u32, Option<u8>, u32)>,
}

impl Game {
    fn new(delay: Duration, loss_percent: u64) -> Self {
        let network = Network::with_faults(delay, loss_percent);
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let physics = physics_classic::BACKEND;
        let server = Server::new(Box::new(endpoint), physics, config(&map())).unwrap();
        let mut game = Self {
            client: network.endpoint(),
            network,
            server,
            address,
            now: Duration::ZERO,
            session: 0,
            seen: 0,
            command: 0,
            sent: 0,
            arrived: 0,
            bytes: 0,
            types: [0; 2],
            told: None,
        };
        game.join(1);
        game
    }

    fn join(&mut self, nonce: u64) {
        self.session = 0;
        (self.sent, self.arrived) = (0, 0);
        let mut packet = ToServer::Hello { nonce };
        while self.session == 0 {
            self.client.send(self.address, &packet.encode()).unwrap();
            for message in self.step() {
                match message {
                    ToClient::Challenge { nonce, token } => {
                        packet = ToServer::Join {
                            nonce,
                            token,
                            password: String::new(),
                            name: None,
                            previous: None,
                        };
                    }
                    ToClient::Welcome { session, .. } => self.session = session,
                    _ => {}
                }
            }
        }
    }

    fn send(&mut self, message: &ToServer) {
        self.sent += 1;
        self.client.send(self.address, &message.encode()).unwrap();
    }

    /// One tick of the server. Returns what arrived.
    fn step(&mut self) -> Vec<ToClient> {
        self.now += TICK;
        self.network.advance(TICK);
        self.server.update(self.now);
        let mut buffer = [0; MAX_PACKET];
        let mut messages = Vec::new();
        while let Some((size, _)) = self.client.receive(&mut buffer).unwrap() {
            let message = ToClient::decode(&buffer[..size]).unwrap();
            if !matches!(
                message,
                ToClient::Welcome { .. } | ToClient::Challenge { .. }
            ) {
                self.arrived += 1;
                self.bytes += size + ADDED;
            }
            match &message {
                ToClient::Snapshot { snapshot, .. } => {
                    self.seen = snapshot.tick;
                    let scores = snapshot.shared.iter().map(Shared::size);
                    self.types[0] += scores.sum::<usize>();
                    let motions = snapshot.motions.iter();
                    self.types[1] += motions.map(|(_, course)| course.size()).sum::<usize>();
                }
                ToClient::Delays { sent, lost, .. } => {
                    self.told = Some((*sent, *lost, self.arrived));
                }
                _ => {}
            }
            messages.push(message);
        }
        messages
    }

    fn input(&mut self) -> ToServer {
        self.command += 1;
        ToServer::Input {
            session: self.session,
            seen: self.seen,
            last: self.command,
            commands: vec![Given {
                command: Command::default(),
                view: Moment::default(),
                actions: 0,
            }],
        }
    }

    fn report(&mut self, lost: Option<u8>, corrections: u16) {
        let report = ToServer::Report {
            session: self.session,
            sent: self.sent + 1,
            lost,
            corrections,
            farthest: 0.5,
        };
        self.send(&report);
    }

    fn play(&mut self, seconds: u32) {
        for tick in 1..=seconds * SECOND {
            let input = self.input();
            self.send(&input);
            if tick % SECOND == 0 {
                self.report(Some(7), 10);
            }
            self.step();
        }
    }

    fn health(&self) -> Health {
        self.server.player_list()[0].health.clone()
    }
}

fn of(health: &Health, kind: Kind) -> f32 {
    let mut kinds = health.kinds.iter();
    kinds
        .find(|(k, _)| *k == kind)
        .map_or(0.0, |(_, size)| *size)
}

fn is_near(a: f32, b: f32, share: f32) -> bool {
    (a - b).abs() <= b * share
}

#[test]
fn a_good_connection_loses_nothing_and_its_traffic_is_counted() {
    let mut game = Game::new(Duration::ZERO, 0);
    game.play(3);
    (game.bytes, game.types) = (0, [0; 2]);
    game.play(SECONDS as u32);
    let health = game.health();
    assert_eq!(health.lost_from_player, Some(0.0));
    assert_eq!(health.lost_to_player, Some(0.07), "the client says so");
    assert_eq!((health.corrections, health.farthest), (2.0, 0.5));
    // Every packet, and the one that says so.
    let (sent, lost, arrived) = game.told.unwrap();
    assert_eq!((sent, lost), (arrived, Some(0)));

    // The seconds of the server begin a little earlier.
    let seconds = SECONDS as f32;
    assert!(is_near(health.to_player, game.bytes as f32 / seconds, 0.02));
    let input = game.input().encode().len() + ADDED;
    let inputs = (input as u32 * SECOND) as f32;
    assert!((inputs..inputs * 1.03).contains(&health.from_player));
    for ((name, share), bytes) in [("score", 0.02), ("block", 0.02)]
        .into_iter()
        .zip(game.types)
    {
        let size = of(&health, Kind::Entity(name.into()));
        assert!(
            size > 0.0 && is_near(size, bytes as f32 / seconds, share),
            "{name}: {size}"
        );
    }
    let sum: f32 = health.kinds.iter().map(|(_, size)| size).sum();
    assert!(is_near(sum, health.to_player, 0.001));
}

#[test]
fn delay_and_loss_have_the_right_values() {
    let mut game = Game::new(Duration::from_millis(50), 20);
    game.play(15);
    let health = game.health();
    let lost = health.lost_from_player.unwrap();
    assert!((0.15..0.25).contains(&lost), "{lost}");
    let (sent, told, arrived) = game.told.unwrap();
    // The player can find out the same about the other way.
    let other_way = 1.0 - arrived as f32 / sent as f32;
    assert!((0.15..0.25).contains(&other_way), "{other_way}");
    assert!((15..25).contains(&told.unwrap()), "{told:?}");
    let delay = health.delay.unwrap().as_secs_f32();
    assert!((0.1..0.17).contains(&delay), "{delay}");
}

#[test]
fn refused_packets_have_arrived_too() {
    let mut game = Game::new(Duration::ZERO, 0);
    game.play(2);
    // Old ones, and far too many.
    let old = game.input();
    for _ in 0..3 * SECOND {
        (0..6).for_each(|_| game.send(&old));
        game.step();
    }
    for _ in 0..2 {
        game.report(None, 0);
        (0..SECOND).for_each(|_| drop(game.step()));
    }
    // Until the last second is over.
    (0..3).for_each(|_| drop(game.step()));
    let health = game.health();
    assert_eq!(health.lost_from_player, Some(0.0));
    let sent = (3 * 6 * SECOND) as usize * (old.encode().len() + ADDED);
    assert!(is_near(
        health.from_player,
        sent as f32 / SECONDS as f32,
        0.05
    ));
}

#[test]
fn reports_are_limited_and_no_input() {
    let mut game = Game::new(Duration::ZERO, 0);
    game.play(1);
    for corrections in 1..=100 {
        game.report(None, corrections);
    }
    game.step();
    let corrections = game.health().corrections * SECONDS as f32;
    assert!((5.0..=15.0).contains(&corrections), "{corrections}");
    // Whoever sends nothing else has gone.
    for _ in 0..11 {
        game.report(None, 0);
        (0..SECOND).for_each(|_| drop(game.step()));
    }
    assert_eq!(game.server.player_count(), 0);
}

#[test]
fn a_silent_player_still_has_the_right_traffic() {
    let mut game = Game::new(Duration::ZERO, 0);
    game.play(3);
    assert!(game.health().from_player > 0.0);
    (0..SECOND * (SECONDS as u32 + 1)).for_each(|_| drop(game.step()));
    let health = game.health();
    assert_eq!(health.from_player, 0.0);
    // Snapshots still come.
    let least = (SECOND / TICKS_PER_SNAPSHOT) as f32 * ADDED as f32;
    assert!(health.to_player > least);
}

#[test]
fn the_next_map_has_types_of_its_own() {
    let mut game = Game::new(Duration::ZERO, 0);
    game.play(2);
    let text = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture a\n\
                entity block name other\nentity score name blue\n";
    let map = map_text::parse(text.as_bytes()).unwrap();
    let physics = physics_classic::BACKEND;
    game.server.change_map(physics, config(&map)).unwrap();
    game.join(2);
    game.play(3);
    let health = game.health();
    assert_eq!(health.lost_from_player, Some(0.0));
    assert!(of(&health, Kind::Entity("score".into())) > 0.0);
    assert_eq!(of(&health, Kind::OtherEntities), 0.0);
}
