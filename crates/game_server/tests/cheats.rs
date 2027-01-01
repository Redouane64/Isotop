// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a server does with cheats, also from a client that doesn't follow the rules.

use game_server::{Config, Server};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::*;
use glam::Vec3;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::net::SocketAddr;
use std::time::Duration;
use world::{EntityType, EntityTypes};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// A floor with a wall, a button in front of the first player, and the second player.
const MAP: &[u8] = b"isotope-map 1
box min -9 -9 -1 max 9 9 0 texture a
box min 5 5 0 max 7 7 3 texture a
spawn at 0 0 0 facing 0
spawn at -6 0 0 facing 0
box min 1 -0.5 1 max 1.2 0.5 2 texture a entity knob
entity counter name knob
entity counter name twin
entity counter name twin
entity plain name rock
";
const AWAY: Vec3 = Vec3::new(-5.0, -6.0, 0.0);

/// Counts how often it was started and let go, and whether a player was behind it.
fn counter() -> EntityType {
    EntityType::new("counter", "")
        .property("use", true, "")
        .state("started", 0.0, "")
        .state("released", 0.0, "")
        .state("by_player", false, "")
        .activatable()
        .logic(|world, id| {
            if world.take_activation(id)? {
                let count: f64 = world.get(id, "started")?;
                world.set(id, "started", count + 1.0)?;
                let has_user = world.user(id)?.is_some();
                world.set(id, "by_player", has_user)?;
            }
            if world.take_release(id)? {
                let count: f64 = world.get(id, "released")?;
                world.set(id, "released", count + 1.0)?;
            }
            Ok(())
        })
}

struct Client {
    endpoint: Endpoint,
    session: u64,
    was_told: bool,
    last: u32,
    command: Command,
    place: Vec3,
    velocity: Vec3,
    others: Vec<Other>,
    answers: Vec<(u32, CheatAnswer)>,
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
    clients: Vec<Client>,
}

impl Game {
    fn new(allows_cheats: bool, players: usize) -> Self {
        let mut entity_types = EntityTypes::default();
        entity_types.register(counter()).unwrap();
        entity_types.register(EntityType::new("plain", "")).unwrap();
        let config = Config {
            map: &map_text::parse(MAP).unwrap(),
            map_name: "test".into(),
            map_checksum: 0,
            max_players: 2,
            entity_types,
        };
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let physics = physics_classic::BACKEND;
        let mut server = Server::new(Box::new(endpoint), physics, config).unwrap();
        if allows_cheats {
            server.allow_cheats(true);
        }
        let mut game = Self {
            network,
            server,
            address,
            now: Duration::ZERO,
            clients: Vec::new(),
        };
        for _ in 0..players {
            game.join();
        }
        game.step(10);
        game
    }

    fn join(&mut self) {
        let mut client = Client {
            endpoint: self.network.endpoint(),
            session: 0,
            was_told: false,
            last: 0,
            command: Command::default(),
            place: Vec3::ZERO,
            velocity: Vec3::ZERO,
            others: Vec::new(),
            answers: Vec::new(),
        };
        let mut packet = ToServer::Hello { nonce: 1 };
        while client.session == 0 {
            client
                .endpoint
                .send(self.address, &packet.encode())
                .unwrap();
            self.step(1);
            let mut buffer = [0; MAX_PACKET];
            while let Some((size, _)) = client.endpoint.receive(&mut buffer).unwrap() {
                match ToClient::decode(&buffer[..size]).unwrap() {
                    ToClient::Challenge { nonce, token } => {
                        packet = ToServer::Join {
                            nonce,
                            token,
                            password: String::new(),
                            name: None,
                            previous: None,
                        };
                    }
                    ToClient::Welcome {
                        session,
                        allows_cheats,
                        ..
                    } => (client.session, client.was_told) = (session, allows_cheats),
                    _ => {}
                }
            }
        }
        self.clients.push(client);
    }

    /// Everyone goes on with their command.
    fn step(&mut self, ticks: u32) {
        for _ in 0..ticks {
            for client in &mut self.clients {
                client.last += 1;
                let input = ToServer::Input {
                    session: client.session,
                    // So every snapshot has everything.
                    seen: 0,
                    last: client.last,
                    commands: vec![Given {
                        command: client.command,
                        view: Moment::default(),
                        actions: 0,
                    }],
                };
                client.endpoint.send(self.address, &input.encode()).unwrap();
            }
            self.now += TICK;
            self.server.update(self.now);
            for client in &mut self.clients {
                client.receive();
            }
        }
    }

    fn send(&mut self, number: u32, cheat: Cheat) {
        let client = &mut self.clients[0];
        let packet = ToServer::Cheat {
            session: client.session,
            number,
            cheat,
        };
        let packet = packet.encode();
        client.endpoint.send(self.address, &packet).unwrap();
    }

    /// The answer to the next cheat.
    fn ask(&mut self, number: u32, cheat: Cheat) -> CheatAnswer {
        self.send(number, cheat);
        self.step(2);
        match std::mem::take(&mut self.clients[0].answers)[..] {
            [(n, answer)] if n == number => answer,
            ref other => panic!("{other:?}"),
        }
    }

    fn sum(&self, name: &str, property: &str) -> f64 {
        let world = self.server.world();
        let found = world.find(name);
        found
            .map(|id| world.get::<f64>(id, property).unwrap())
            .sum()
    }
}

impl Client {
    fn receive(&mut self) {
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Snapshot { snapshot, .. } => {
                    self.place = snapshot.you.position;
                    self.velocity = snapshot.you.velocity;
                    let others = snapshot.others.iter();
                    self.others = others.map(|change| change.apply(None)).collect();
                }
                ToClient::CheatAnswer { number, answer, .. } => {
                    self.answers.push((number, answer));
                }
                _ => {}
            }
        }
    }
}

fn activate(name: &str) -> Cheat {
    Cheat::Activate(name.into())
}

#[test]
fn without_permission_nothing_happens() {
    let mut game = Game::new(false, 1);
    assert!(!game.clients[0].was_told);
    let start = game.clients[0].place;
    assert_eq!(game.ask(1, Cheat::GoTo(AWAY)), CheatAnswer::NotAllowed);
    assert_eq!(game.ask(2, activate("twin")), CheatAnswer::NotAllowed);
    // Not even whether there is such a thing.
    assert_eq!(game.ask(3, activate("nobody")), CheatAnswer::NotAllowed);
    game.step(10);
    assert_eq!(game.clients[0].place, start);
    assert_eq!(game.sum("twin", "started"), 0.0);
}

#[test]
fn a_player_goes_where_there_is_room() {
    let mut game = Game::new(true, 2);
    assert!(game.clients[0].was_told);
    game.clients[0].command.forward = 127;
    game.step(5);
    let jumps = game.clients[1].others[0].jumps;
    game.clients[0].command.forward = 0;
    assert_eq!(game.ask(1, Cheat::GoTo(AWAY)), CheatAnswer::Done);
    assert!(game.clients[0].place.distance(AWAY) < 0.01);
    assert!(game.clients[0].velocity.length() < 0.01);
    // Nobody sees a way to there.
    assert_eq!(game.clients[1].others[0].jumps, (jumps + 1) % 4);

    let here = game.clients[0].place;
    let places = [
        // In the wall, in the floor, and in the other player.
        Vec3::new(6.0, 6.0, 0.0),
        Vec3::new(0.0, 0.0, -0.5),
        game.clients[1].place,
        // Without a floor, and outside.
        Vec3::new(50.0, 0.0, 0.0),
        Vec3::new(2000.0, 0.0, 0.0),
    ];
    for (number, place) in (2..).zip(places) {
        let answer = game.ask(number, Cheat::GoTo(place));
        assert_eq!(answer, CheatAnswer::NoRoom, "{place}");
        assert_eq!(game.clients[0].place, here, "{place}");
        game.step(10);
    }
}

#[test]
fn a_player_who_goes_away_lets_go() {
    let mut game = Game::new(true, 1);
    game.clients[0].command.use_key = true;
    game.step(10);
    assert_eq!(game.sum("knob", "released"), 0.0);
    assert_eq!(game.ask(1, Cheat::GoTo(AWAY)), CheatAnswer::Done);
    game.step(10);
    assert_eq!(game.sum("knob", "released"), 1.0);
}

#[test]
fn everything_with_a_name_is_activated_by_the_player() {
    let mut game = Game::new(true, 1);
    assert_eq!(game.ask(1, activate("twin")), CheatAnswer::Done);
    assert_eq!(game.sum("twin", "started"), 2.0);
    assert_eq!(game.sum("knob", "started"), 0.0);
    let world = game.server.world();
    for id in world.find("twin") {
        assert!(world.get::<bool>(id, "by_player").unwrap());
    }
    // Scripts can't start it either.
    assert_eq!(game.ask(2, activate("rock")), CheatAnswer::NoEntity);
    assert_eq!(game.ask(3, activate("nobody")), CheatAnswer::NoEntity);
}

#[test]
fn a_repeated_packet_only_repeats_the_answer() {
    let mut game = Game::new(true, 1);
    game.send(1, activate("knob"));
    game.send(1, activate("knob"));
    game.step(2);
    assert_eq!(game.clients[0].answers, [(1, CheatAnswer::Done)]);
    game.send(1, activate("knob"));
    game.step(2);
    assert_eq!(game.clients[0].answers, [(1, CheatAnswer::Done); 2]);
    assert_eq!(game.sum("knob", "started"), 1.0);
    game.send(5, activate("knob"));
    game.step(2);
    // Older ones that come late.
    game.send(1, activate("knob"));
    game.send(4, activate("knob"));
    game.step(2);
    assert_eq!(game.clients[0].answers.len(), 3);
    assert_eq!(game.sum("knob", "started"), 2.0);
}

#[test]
fn a_flood_of_cheats_is_cut_off() {
    let mut game = Game::new(true, 1);
    for number in 1..=10 * TICKS_PER_SECOND {
        game.send(2 * number, activate("knob"));
        game.send(2 * number + 1, activate("knob"));
        game.step(1);
    }
    let started = game.sum("knob", "started");
    // So many at once, and then 10 per second.
    assert!((50.0..=121.0).contains(&started), "{started}");
    assert_eq!(game.server.player_count(), 1);
}
