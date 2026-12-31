// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A full game in which everyone uses an item at once.

use game_server::{Config, Server};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::*;
use item_scripts::{ItemScripts, Times};
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use script_api::Languages;
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::time::Duration;
use world::{EntityType, EntityTypes, Item};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

struct Player {
    endpoint: Endpoint,
    session: u64,
    last: u32,
    /// By tick and number.
    heard: BTreeSet<(u32, u8)>,
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    tick: u32,
    players: Vec<Player>,
}

impl Game {
    /// Everyone holds an item with this script, and stands in a square.
    fn new(script: &str) -> Self {
        let spawns = (0..MAX_PLAYERS).map(|i| format!("spawn at {} {} 0\n", i % 6, i / 6));
        let map = format!(
            "isotope-map 1\nbox min -90 -90 -1 max 90 90 0 texture a\nentity giver\n{}",
            spawns.collect::<String>()
        );
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut entity_types = EntityTypes::default();
        let giver = EntityType::new("giver", "").logic(|world, _| {
            let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
            for player in players {
                if world.held(player).is_none() {
                    world.hold(player, Item::new("horn").ok());
                }
            }
            Ok(())
        });
        entity_types.register(giver).unwrap();
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players: MAX_PLAYERS,
            entity_types,
        };
        let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        let actions = ["blow".to_string()];
        server.set_actions(actions.clone());
        let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
        let languages = registry.slot::<Languages>();
        let files = vec![("horn.luau".into(), script.into())];
        // Far more than the script needs, even on a busy computer.
        let long = Duration::from_secs(20);
        let times = Times {
            step: long,
            call: long,
            load: long,
        };
        let (scripts, errors) = ItemScripts::new(files, languages, &actions, times);
        assert!(errors.is_empty(), "{errors:?}");
        server.set_item_scripts(scripts);
        let mut game = Self {
            network,
            server,
            address,
            tick: 0,
            players: Vec::new(),
        };
        for _ in 0..MAX_PLAYERS {
            game.join();
        }
        game
    }

    fn join(&mut self) {
        let mut endpoint = self.network.endpoint();
        let mut packet = ToServer::Hello { nonce: 1 };
        loop {
            endpoint.send(self.address, &packet.encode()).unwrap();
            self.step(false);
            let mut buffer = [0; MAX_PACKET];
            while let Some((size, _)) = endpoint.receive(&mut buffer).unwrap() {
                match ToClient::decode(&buffer[..size]).unwrap() {
                    ToClient::Challenge { nonce, token } => {
                        packet = ToServer::Join { nonce, token };
                    }
                    ToClient::Welcome { session, .. } => {
                        self.players.push(Player {
                            endpoint,
                            session,
                            last: 0,
                            heard: BTreeSet::new(),
                        });
                        return;
                    }
                    _ => {}
                }
            }
        }
    }

    /// Everyone gives one command.
    fn step(&mut self, blows: bool) {
        for player in &mut self.players {
            player.last += 1;
            let input = ToServer::Input {
                session: player.session,
                seen: 0,
                last: player.last,
                commands: vec![Given {
                    command: Command::default(),
                    view: Moment::default(),
                    actions: blows.into(),
                }],
            };
            let packet = input.encode();
            player.endpoint.send(self.address, &packet).unwrap();
        }
        self.server.update(TICK * self.tick);
        self.tick += 1;
        let mut buffer = [0; MAX_PACKET];
        for player in &mut self.players {
            while let Some((size, _)) = player.endpoint.receive(&mut buffer).unwrap() {
                if let ToClient::Sounds { sounds, .. } = ToClient::decode(&buffer[..size]).unwrap()
                {
                    let sounds = sounds.iter().map(|played| (played.tick, played.number));
                    player.heard.extend(sounds);
                }
            }
        }
    }
}

#[test]
fn everyone_hears_all_sounds_of_a_full_game() {
    let script = "function step(now) if pressed('blow') then play_sound('horn', 80) end end";
    let mut game = Game::new(script);
    // The last one who joined gets the item.
    game.step(false);
    game.step(true);
    for _ in 0..30 {
        game.step(false);
    }
    for player in &game.players {
        assert_eq!(player.heard.len(), MAX_PLAYERS);
    }
}
