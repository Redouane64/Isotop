// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Everyone sees the lamps of a map shine as the server says.

use game_client::session::Session;
use game_server::{Config, Server};
use game_shared::TICKS_PER_SECOND;
use net_memory::Network;
use physics_api::Command;
use std::net::SocketAddr;
use std::time::Duration;
use world::{EntityType, EntityTypes, Shine};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

/// The first entity is of a type that nobody knows, so its light stays as it is.
const MAP: &str = "isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
entity mystery name mystery
entity lamp name plain
entity lamp name changing then f after 30
entity lamp name leaving after 30
light at 0 0 1 radius 5 entity leaving
light at 0 0 2 radius 5 entity changing
light at 0 0 3 radius 5
light at 0 0 4 radius 5 entity mystery
light at 0 0 5 radius 5 entity changing";

/// Shines as `then` says from some tick on. Without that, it is removed.
fn lamp() -> EntityType {
    EntityType::new("lamp", "")
        .property("then", "", "")
        .property("after", f64::MAX, "")
        .logic(|world, id| {
            if f64::from(world.tick()) < world.get::<f64>(id, "after")? {
                return Ok(());
            }
            match Shine::new(world.get::<&str>(id, "then")?) {
                Ok(shine) => world.set_shine(id, shine),
                Err(_) => world.remove(id),
            }
        })
}

struct Game {
    map: String,
    network: Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
    sessions: Vec<Session>,
}

impl Game {
    fn new(map: &str, network: Network) -> Self {
        let parsed = map_text::parse(map.as_bytes()).unwrap();
        let mut entity_types = EntityTypes::default();
        entity_types.register(lamp()).unwrap();
        let config = Config {
            map: &parsed,
            map_name: "test".into(),
            map_checksum: 1,
            max_players: 4,
            entity_types,
        };
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        Self {
            map: map.into(),
            network,
            server,
            address,
            now: Duration::ZERO,
            sessions: Vec::new(),
        }
    }

    fn join(&mut self) {
        let map = self.map.clone();
        let session = Session::new(
            Box::new(self.network.endpoint()),
            self.address,
            physics_classic::BACKEND,
            Box::new(move |_| Ok((map_text::parse(map.as_bytes()).unwrap(), 1))),
        );
        self.sessions.push(session.unwrap());
    }

    fn run(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            for session in &mut self.sessions {
                session.update(self.now, Command::default()).unwrap();
            }
        }
    }

    fn lamps(&self) -> Vec<Vec<f32>> {
        self.sessions.iter().map(Session::lamps).collect()
    }
}

#[test]
fn everyone_sees_how_lamps_shine_now_also_who_joins_late() {
    let mut game = Game::new(MAP, Network::default());
    game.join();
    assert_eq!(game.lamps(), [[0.0; 0]]);
    game.run(20);
    assert_eq!(game.lamps(), [[1.0; 3]]);
    game.run(40);
    assert_eq!(game.lamps(), [[1.0, 0.2, 0.0]]);
    game.join();
    game.run(20);
    assert_eq!(game.lamps(), [[1.0, 0.2, 0.0]; 2]);
}

#[test]
fn a_lamp_flickers_at_the_same_ticks_for_everyone() {
    let mut game = Game::new(&MAP.replace("then f", "then az"), Network::default());
    game.join();
    game.run(50);
    game.join();
    game.run(50);
    let mut seen = Vec::new();
    for _ in 0..24 {
        game.run(1);
        let lamps = game.lamps();
        assert_eq!(lamps[0], lamps[1]);
        seen.push(lamps[0][1]);
    }
    // Six ticks each.
    assert_eq!(seen.iter().filter(|share| **share == 1.0).count(), 12);
    assert_eq!(seen.chunk_by(|a, b| a == b).map(<[_]>::len).max(), Some(6));
}

#[test]
fn a_saved_game_goes_on_with_the_same_lamps() {
    let mut game = Game::new(MAP, Network::default());
    game.join();
    game.run(60);
    let saved = game.server.save().unwrap();
    // The entities of the changed map begin with other ids.
    let map = MAP.replace("entity lamp name plain", "entity lamp\nentity lamp");
    let mut later = Game::new(&map, Network::default());
    later.server.restore(&saved).unwrap();
    assert!(later.server.save().unwrap() == saved);
    later.join();
    later.run(20);
    assert_eq!(later.lamps(), [[1.0, 0.2, 0.0]]);
}

#[test]
fn all_lamps_arrive_on_a_bad_connection() {
    let pattern = "k".repeat(Shine::MAX_LENGTH);
    let lamp = |i| {
        format!(
            "\nentity lamp name l{i} then {pattern} after 200\nlight at 0 0 1 radius 5 entity l{i}"
        )
    };
    let lamps: String = (0..map_api::MAX_SWITCHED).map(lamp).collect();
    let map = format!("isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture a{lamps}");
    let mut game = Game::new(&map, Network::with_faults(Duration::from_millis(40), 15));
    game.join();
    game.run(190);
    assert_eq!(game.lamps(), [[1.0; map_api::MAX_SWITCHED]]);
    game.run(130);
    assert_eq!(game.lamps(), [[0.4; map_api::MAX_SWITCHED]]);
}
