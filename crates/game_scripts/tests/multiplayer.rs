// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Entities that scripts define, from the text of a map to players far away.

mod common;

use common::LONG;
use game_client::session::Session;
use game_scripts::Times;
use game_server::{Config, Server};
use glam::Vec3;
use net_api::Network as _;
use physics_api::Command;
use std::time::Duration;
use world::World;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

struct Game {
    network: net_memory::Network,
    server: Server,
    players: [Session; 2],
    now: Duration,
}

impl Game {
    /// Two players on a slow network that loses packets.
    fn new(script: (&str, &str), map: &str) -> Self {
        let times = Times {
            step: LONG,
            call: LONG,
        };
        let (entity_types, errors) = common::types(&[script], times);
        assert!(errors.is_empty(), "{errors:?}");
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut checked = World::new(common::types(&[script], times).0, TICK);
        let warnings = game_server::create_entities(&mut checked, &map);
        assert_eq!(warnings.total, 0, "{warnings:?}");

        let network = net_memory::Network::with_faults(Duration::from_millis(100), 2);
        let transport = network.open(([127, 0, 0, 1], 0).into()).unwrap();
        let address = transport.address().unwrap();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 1,
            max_players: 2,
            entity_types,
        };
        let physics = physics_classic::BACKEND;
        let server = Server::new(transport, physics, config).unwrap();
        let players = [(); 2].map(|()| {
            let map = map.clone();
            let load_map = move |_: &str| Ok((map.clone(), 1));
            let transport = Box::new(network.endpoint());
            Session::new(transport, address, physics, Box::new(load_map)).unwrap()
        });
        Self {
            network,
            server,
            players,
            now: Duration::ZERO,
        }
    }

    /// The first player holds the use key or not, and the second does nothing.
    fn play(&mut self, seconds: f32, use_key: bool) {
        for _ in 0..(seconds * 60.0) as u32 {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            let commands = [use_key, false].map(|use_key| Command {
                use_key,
                ..Command::default()
            });
            for (player, command) in self.players.iter_mut().zip(commands) {
                player.update(self.now, command).unwrap();
            }
        }
    }

    /// Whether both players see the shapes of the first entity here.
    fn check_seen(&self, expected: Vec3) {
        for player in &self.players {
            let seen = player.movers(self.now)[0];
            assert!(seen.distance(expected) < 0.001, "{seen}, not {expected}");
        }
    }
}

const ROOM: &str = "isotope-map 1
spawn at 0 0 0
spawn at 0 3 0
box min -9 -9 -1 max 9 9 0 texture a";

#[test]
fn a_type_in_the_language_for_tests_works_for_every_player() {
    let script = r#"
        entity_type "switch" "Starts_others_a_little_later"
        needs_shapes
        links "target" "What_it_starts"
        state "used_at" 0 "When"
        function used self
            let now = time
            set self "used_at" now
            set_timer self 0.5
        end
        function timer self
            activate_links self "target"
        end"#;
    let map = format!(
        "{ROOM}
        entity door name hatch move \"0 0 2\" speed 8 wait -1
        box min 5 5 0 max 6 6 2 texture a entity hatch
        entity switch name switch target hatch
        box min 1 -1 0 max 1.2 1 2 texture a entity switch"
    );
    let mut game = Game::new(("scripts/switch.toy", script), &map);
    game.play(1.0, false);
    game.check_seen(Vec3::ZERO);
    game.play(2.0, true);
    game.check_seen(Vec3::Z * 2.0);
    let world = game.server.world();
    let switch = world.find("switch").next().unwrap();
    assert!(world.get::<f64>(switch, "used_at").unwrap() > 0.5);
}

/// The blocks of code in `docs/scripts.md` below this heading.
fn tutorial() -> [String; 2] {
    let text = include_str!("../../../docs/scripts.md").replace("\r\n", "\n");
    let (_, text) = text.split_once("## Your first script").unwrap();
    let block = |start: &str| {
        let (_, rest) = text.split_once(start).unwrap();
        rest.split_once("```").unwrap().0.to_string()
    };
    [block("```luau\n"), block("```text\n")]
}

#[test]
fn the_tutorial_works_for_every_player() {
    let [script, entity] = tutorial();
    let map = format!("{ROOM}\n{entity}");
    let mut game = Game::new(("scripts/pillar.luau", &script), &map);
    game.play(1.0, false);
    game.check_seen(Vec3::ZERO);
    game.play(1.5, true);
    let down = Vec3::new(0.0, 0.0, -1.9);
    game.check_seen(down);
    let uses = |game: &Game| -> f64 {
        let world = game.server.world();
        let pillar = world.find("pillar").next().unwrap();
        world.get(pillar, "uses").unwrap()
    };
    assert_eq!(uses(&game), 1.0);
    // The timer brings it back, and holding the key is not another press.
    game.play(4.0, true);
    game.check_seen(Vec3::ZERO);
    assert_eq!(uses(&game), 1.0);
}
