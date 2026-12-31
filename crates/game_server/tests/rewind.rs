// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How far a client can make the server go back in time, and what it remembers.

use game_server::{Config, Server};
use game_shared::protocol::*;
use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT, tick_time};
use glam::Vec3;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::net::SocketAddr;
use std::time::Duration;
use world::PlayerId;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    tick: u32,
}

/// Speaks the protocol by hand.
struct Client {
    endpoint: Endpoint,
    session: u64,
    last: u32,
}

impl Game {
    /// The first player gets the first spawn, and so on.
    fn new(map: &str) -> Self {
        let map = map_text::parse(format!("isotope-map 1\n{map}").as_bytes()).unwrap();
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players: 2,
            entity_types: Default::default(),
        };
        let server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        Self {
            network,
            server,
            address,
            tick: 0,
        }
    }

    fn step(&mut self) {
        self.server.update(TICK * self.tick);
        self.tick += 1;
    }

    fn join(&mut self) -> Client {
        let mut endpoint = self.network.endpoint();
        let mut packet = ToServer::Hello { nonce: 1 };
        loop {
            endpoint.send(self.address, &packet.encode()).unwrap();
            self.step();
            let mut buffer = [0; MAX_PACKET];
            while let Some((size, _)) = endpoint.receive(&mut buffer).unwrap() {
                match ToClient::decode(&buffer[..size]).unwrap() {
                    ToClient::Challenge { nonce, token } => {
                        packet = ToServer::Join { nonce, token };
                    }
                    ToClient::Welcome { session, .. } => {
                        return Client {
                            endpoint,
                            session,
                            last: 0,
                        };
                    }
                    _ => {}
                }
            }
        }
    }

    fn send(&self, client: &mut Client, command: Command, view: f64) {
        client.last += 1;
        let view = Moment::new(view);
        let input = ToServer::Input {
            session: client.session,
            last: client.last,
            commands: vec![Given {
                command,
                view,
                actions: 0,
            }],
        };
        client.endpoint.send(self.address, &input.encode()).unwrap();
    }

    /// Whether the first player hits someone who stands here.
    fn hits(&self, place: Vec3) -> bool {
        let beside = Vec3::X * 2.0;
        self.hits_between(place - beside, place + beside)
    }

    /// Or someone who stands between these places.
    fn hits_between(&self, from: Vec3, to: Vec3) -> bool {
        let shooter = self.server.figures().next().unwrap().0;
        let (from, to) = (from + Vec3::Z, to + Vec3::Z);
        let hit = self.server.trace_players_as_seen_by(shooter, from, to);
        hit.is_some()
    }

    fn second(&self) -> Option<(PlayerId, Vec3)> {
        let (id, figure) = self.server.figures().nth(1)?;
        Some((id, figure.position))
    }
}

const FLOOR: &str = "box min -90 -90 -1 max 90 90 0 texture a
spawn at -9 0 0
spawn at 0 0 0
spawn at 0 20 0";

#[test]
fn a_made_up_moment_is_at_most_half_a_second_ago() {
    let mut game = Game::new(FLOOR);
    let (mut shooter, mut runner) = (game.join(), game.join());
    let run = Command {
        side: 127,
        ..Command::default()
    };
    // Where the runner was at each snapshot.
    let mut places = Vec::new();
    for _ in 0..2 * TICKS_PER_SECOND {
        let now = tick_time(game.tick);
        game.send(&mut runner, run, now);
        game.step();
        places.push(game.second().unwrap().1);
    }
    for (away, back) in [
        (0.0, 0),
        (-0.2, 12),
        (-0.5, 30),
        (-0.6, 30),
        (-40.0, 30),
        (0.2, 0),
        (40.0, 0),
    ] {
        // The first tick is number 1, at 0 seconds.
        let tick = game.tick + 1;
        game.send(&mut shooter, Command::default(), tick_time(tick) + away);
        game.send(&mut runner, run, 0.0);
        game.step();
        places.push(game.second().unwrap().1);
        let place = places[places.len() - 1 - back];
        assert!(game.hits(place), "{away}");
        // The figure is 0.3 m deep there, and a tick is 0.135 m.
        for off in [0.5, -0.5] {
            assert!(!game.hits(place + Vec3::Y * off), "{away} {off}");
        }
    }
}

#[test]
fn whoever_left_cannot_be_hit_in_the_past() {
    let mut game = Game::new(FLOOR);
    let (mut shooter, mut other) = (game.join(), game.join());
    for _ in 0..TICKS_PER_SECOND {
        game.send(&mut other, Command::default(), 0.0);
        game.step();
    }
    let (before, first) = game.second().unwrap();
    let session = other.session;
    let bye = ToServer::Bye { session };
    other.endpoint.send(game.address, &bye.encode()).unwrap();
    let mut other = game.join();
    game.send(&mut other, Command::default(), 0.0);
    for _ in 0..TICKS_PER_SNAPSHOT {
        game.step();
    }
    let (after, second) = game.second().unwrap();
    assert!(before != after && first.distance(second) > 10.0);
    for ago in 0..=30 {
        let view = tick_time(game.tick + 1 - ago);
        game.send(&mut shooter, Command::default(), view);
        game.step();
        // Neither there nor on the way.
        assert!(!game.hits_between(first, first.lerp(second, 0.9)), "{ago}");
    }
}

/// Someone falls out of the map, and is put at the first spawn.
#[test]
fn nobody_can_be_hit_on_the_way_of_a_jump() {
    let mut game = Game::new(
        "box min -9 -9 -999 max 9 9 -998 texture a
spawn at 0 0 -998
spawn at 50 0 -998",
    );
    let (mut shooter, mut other) = (game.join(), game.join());
    let mut places: Vec<Vec3> = Vec::new();
    let is_jump = |two: &[Vec3]| two[0].distance(two[1]) > 40.0;
    // Until that was 13 ticks ago.
    while places.len() < 14 || !is_jump(&places[places.len() - 14..][..2]) {
        game.send(&mut shooter, Command::default(), 0.0);
        game.send(&mut other, Command::default(), 0.0);
        game.step();
        places.extend(game.second().map(|(_, place)| place));
        assert!(places.len() < 10_000);
    }
    let [before, after] = [14, 13].map(|back| places[places.len() - back]);
    assert_eq!(after, Vec3::new(0.0, 0.0, -998.0));
    let (mut old, mut new) = (0, 0);
    // Every tick from before the jump until after it.
    for tick in 0..28 {
        let view = tick_time(game.tick + 1 - 28);
        game.send(&mut shooter, Command::default(), view);
        game.step();
        old += u32::from(game.hits(before));
        new += u32::from(game.hits(after));
        let way = [0.1, 0.9].map(|share| before.lerp(after, share));
        assert!(!game.hits_between(way[0], way[1]), "{tick}");
    }
    assert!(old > 0 && new > 0, "{old} {new}");
}
