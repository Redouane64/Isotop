// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A full game in which everyone uses an item at once, and in which a lot more happens.

use game_server::{Config, Server};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::*;
use item_scripts::{ItemScripts, Times};
use net_api::{MAX_DATAGRAM, MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use script_api::Languages;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Duration;
use world::{
    Burst, EntityType, EntityTypes, Item, Projectile, ProjectileId, Sound, Track, Vec3, World,
};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

/// The tick at which everyone has joined and holds the item.
const START: u32 = 1000;

struct Player {
    endpoint: Endpoint,
    session: u64,
    last: u32,
    /// How often, by tick and number.
    heard: BTreeMap<(u32, u8), u32>,
    burst: BTreeMap<(u32, u8), u32>,
    /// How often the player was told of these and of their ends.
    flew: BTreeMap<(ProjectileId, bool), u32>,
    track: Option<Track>,
    /// What arrived in each step, in bytes of whole datagrams.
    bytes: Vec<usize>,
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    tick: u32,
    players: Vec<Player>,
}

impl Game {
    /// Everyone holds an item that sounds, and stands in a square. More can happen at each
    /// tick.
    fn new(more: fn(&mut World)) -> Self {
        let script = "function step(now) if pressed('blow') then play_sound('horn', 80) end end";
        let spawns = (0..MAX_PLAYERS).map(|i| format!("spawn at {} {} 0\n", i % 6, i / 6));
        let map = format!(
            "isotope-map 1\nbox min -90 -90 -1 max 90 90 0 texture a\nentity giver name giver\n{}",
            spawns.collect::<String>()
        );
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut entity_types = EntityTypes::default();
        let giver = EntityType::new("giver", "").logic(move |world, _| {
            more(world);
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
                        packet = ToServer::Join {
                            nonce,
                            token,
                            password: String::new(),
                            name: None,
                            previous: None,
                        };
                    }
                    ToClient::Welcome { session, .. } => {
                        self.players.push(Player {
                            endpoint,
                            session,
                            last: 0,
                            heard: BTreeMap::new(),
                            burst: BTreeMap::new(),
                            flew: BTreeMap::new(),
                            track: None,
                            bytes: Vec::new(),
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
            let mut bytes = 0;
            while let Some((size, _)) = player.endpoint.receive(&mut buffer).unwrap() {
                // With what encryption, UDP and IP add.
                bytes += size + MAX_DATAGRAM - MAX_PACKET + 28;
                match ToClient::decode(&buffer[..size]).unwrap() {
                    ToClient::Sounds { sounds, .. } => {
                        for played in sounds {
                            *player
                                .heard
                                .entry((played.tick, played.number))
                                .or_default() += 1;
                        }
                    }
                    ToClient::Bursts { bursts, .. } => {
                        for shown in bursts {
                            *player.burst.entry((shown.tick, shown.number)).or_default() += 1;
                        }
                    }
                    ToClient::Flights { flights, .. } => {
                        for (id, flight) in flights {
                            let is_end = matches!(flight, Flight::End { .. });
                            *player.flew.entry((id, is_end)).or_default() += 1;
                        }
                    }
                    ToClient::Music { track, .. } => player.track = track,
                    // Or they would be repeated all the time.
                    ToClient::Rows { upto, .. } => {
                        let talk = ToServer::Talk {
                            session: player.session,
                            heard: 0,
                            listed: upto,
                            ask: None,
                        };
                        let packet = talk.encode();
                        player.endpoint.send(self.address, &packet).unwrap();
                    }
                    _ => {}
                }
            }
            player.bytes.push(bytes);
        }
    }
}

/// Something that flies for a moment.
fn dart(y: f32) -> Projectile {
    Projectile {
        model: Item::new("dart").unwrap(),
        position: Vec3::new(-9.0, y, 3.0),
        velocity: Vec3::X * 20.0,
        by: None,
        owner: None,
        falls: false,
        bounces: false,
        after_ticks: Some(20),
    }
}

#[test]
fn everyone_hears_all_sounds_of_a_full_game() {
    let mut game = Game::new(|world| {
        if world.tick() == START + 10 {
            world.launch(dart(0.0)).unwrap();
            world.burst(Burst::new(Vec3::Z, 1.0, &[]).unwrap());
        }
    });
    // The last one who joined gets the item.
    while game.tick < START {
        game.step(false);
    }
    game.step(true);
    for _ in 0..60 {
        game.step(false);
    }
    for player in &game.players {
        assert_eq!(player.heard.len(), MAX_PLAYERS);
        // Nothing was left out, although it is much for a moment.
        assert!(player.heard.values().all(|times| *times == 10));
        assert_eq!(player.burst.values().collect::<Vec<_>>(), [&5]);
        assert_eq!(player.flew.len(), 2);
        assert!(player.flew.values().all(|times| *times >= 5));
    }
}

#[test]
fn nobody_gets_more_data_than_the_limit_and_everyone_still_hears_everything() {
    let mut game = Game::new(|world| {
        let tick = world.tick();
        if tick < START {
            return;
        }
        for i in 0..2 {
            let y = (tick % 40) as f32 / 2.0 + i as f32;
            world.launch(dart(y)).unwrap();
            let place = Vec3::new(y, 9.0, 1.0);
            world.burst(Burst::new(place, 1.0, &[]).unwrap());
        }
        if tick % 10 == 0 {
            world.play_sound(Sound::new("bang", Vec3::Y * 20.0, 50.0).unwrap());
        }
        if tick == START + 100 {
            let id = world.find("giver").next().unwrap();
            world.set_music(id, Track::new("fight").ok()).unwrap();
        }
    });
    while game.tick < START {
        game.step(false);
    }
    let seconds = 10;
    let steps = seconds * TICKS_PER_SECOND;
    for step in 0..steps {
        game.step(step % 20 == 0);
        if game.tick == START + 100 + 10 {
            assert!(game.players.iter().all(|player| player.track.is_some()));
        }
    }
    for _ in 0..20 {
        game.step(false);
    }
    for player in &game.players {
        let seconds = player.bytes.windows(TICKS_PER_SECOND as usize);
        let most = seconds.map(|second| second.iter().sum::<usize>()).max();
        // Close to it too, or this game would not be enough to reach it.
        assert!((50_000..=64_000).contains(&most.unwrap()), "{most:?}");
        let horns = MAX_PLAYERS as u32 * steps / 20;
        let bangs = (steps + 20) / 10;
        assert_eq!(player.heard.len() as u32, horns + bangs);
        // The very last can still wait for room.
        let bursts = player.burst.keys();
        let bursts = bursts.filter(|(tick, _)| *tick <= START + steps).count();
        assert_eq!(bursts as u32, 2 * steps);
        // Those at the end still fly.
        assert!(player.flew.len() as u32 >= 2 * 2 * steps);
    }
}
