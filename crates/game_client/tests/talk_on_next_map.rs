// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players write to each other while their server goes on with another map, over a slow
//! network that loses packets.

use game_client::session::{Contact, Session, SessionError};
use game_server::{Config, Server};
use map_api::Map;
use net_memory::Network;
use physics_api::Command;
use std::collections::BTreeMap;
use std::time::Duration;
use world::{Channel, EntityType, EntityTypes, PlayerName, Sent, TalkText};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
const SECOND: u32 = 60;
const ROOM: &[u8] = b"isotope-map 1
box min -9 -9 -1 max 9 9 0 texture a
spawn at 0 0 0
spawn at 3 0 0
spawn at 0 3 0
entity chat
";

fn map() -> Map {
    map_text::parse(ROOM).unwrap()
}

/// Passes on what players write: in the channel `team` to those whose names begin with the
/// same letter, and else to everyone.
fn chat() -> EntityType {
    EntityType::new("chat", "").logic(|world, id| {
        while let Some(said) = world.take_said(id)? {
            let team = |id| {
                let name = world.listed(id)?.name.as_str();
                name.chars().next()
            };
            let mates = world.players().iter().map(|player| player.id);
            let mates = mates.filter(|mate| team(*mate) == team(said.player));
            let to = (said.channel.as_str() == "team").then(|| mates.collect());
            world.send_text(Sent {
                from: Some(said.player),
                channel: said.channel,
                text: said.text,
                to,
            });
        }
        Ok(())
    })
}

fn config(map: &Map) -> Config<'_> {
    let mut entity_types = EntityTypes::default();
    entity_types.register(chat()).unwrap();
    Config {
        map,
        map_name: "test".into(),
        map_checksum: 1,
        max_players: 4,
        entity_types,
    }
}

fn load(_: &str) -> Result<(Map, u64), Box<dyn std::error::Error>> {
    Ok((map(), 1))
}

struct Game {
    network: Network,
    server: Server,
    now: Duration,
    /// By the name that they want. `None` only while they join again.
    players: Vec<(&'static str, Option<Session>)>,
}

impl Game {
    fn new(network: Network, names: &[&'static str]) -> Self {
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let server = new_server(endpoint);
        let players = names.iter().map(|name| {
            let contact = Contact::new(Box::new(network.endpoint()), address);
            (*name, Some(join(contact, name)))
        });
        let players = players.collect();
        let mut game = Self {
            network,
            server,
            now: Duration::ZERO,
            players,
        };
        game.run(4 * SECOND);
        assert_eq!(game.server.player_count(), names.len());
        game
    }

    fn run(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            for (name, player) in &mut self.players {
                let mut session = player.take().unwrap();
                match session.update(self.now, Command::default()) {
                    Ok(()) => {}
                    Err(SessionError::NextMap) => {
                        let heard = session.heard().len();
                        session = join(session.into_contact(), name);
                        assert_eq!(session.heard().len(), heard, "they can still read it");
                    }
                    Err(error) => panic!("{error}"),
                }
                *player = Some(session);
            }
        }
    }

    fn player(&mut self, player: usize) -> &mut Session {
        self.players[player].1.as_mut().unwrap()
    }

    fn say(&mut self, player: usize, channel: &str, text: &str) {
        let (channel, text) = (Channel::new(channel), TalkText::new(text));
        assert!(self.player(player).say(channel.unwrap(), text.unwrap()));
    }

    fn change_map(&mut self) {
        let next = self
            .server
            .change_map(physics_classic::BACKEND, config(&map()));
        next.unwrap();
    }

    /// What a player heard from another one, by the name of that one.
    fn heard(&mut self, player: usize, from: &str) -> Vec<String> {
        let heard = self.player(player).heard();
        let heard = heard.iter().filter(|heard| {
            let (_, name) = heard.from.as_ref().unwrap();
            name.as_str() == from
        });
        heard.map(|heard| heard.text.as_str().into()).collect()
    }

    /// Who plays, by their number, as one of them knows it.
    fn names(&mut self, player: usize) -> BTreeMap<u32, String> {
        let players = self.player(player).players();
        let names = players.iter().map(|p| (p.number, p.name.as_str().into()));
        names.collect()
    }
}

fn new_server(endpoint: net_memory::Endpoint) -> Server {
    Server::new(Box::new(endpoint), physics_classic::BACKEND, config(&map())).unwrap()
}

fn join(contact: Contact, name: &str) -> Session {
    let physics = physics_classic::BACKEND;
    let mut session = Session::with(contact, physics, Box::new(load)).unwrap();
    session.set_name(PlayerName::new(name));
    session
}

#[test]
fn each_text_arrives_once_and_in_order_although_the_map_changes() {
    // The maps change at other moments of the way of each text.
    for moment in 0..12 {
        let network = Network::with_faults(Duration::from_millis(200), 5);
        let mut game = Game::new(network, &["Ann", "Ann", "Ann"]);
        let before = game.names(0);
        assert_eq!(before.len(), 3);
        let texts: Vec<String> = (0..8).map(|i| format!("text {i}")).collect();
        for text in &texts {
            (0..3).for_each(|player| game.say(player, "", text));
        }
        game.run(7 * moment);
        game.change_map();
        // The second time, they are still joining, have just joined or already write.
        game.run(10 * moment);
        game.change_map();
        game.run(3 * SECOND);
        game.change_map();
        game.run(20 * SECOND);
        for player in 0..3 {
            for name in before.values() {
                assert_eq!(game.heard(player, name), texts, "{player}, moment {moment}");
            }
            // Old texts still have the number of who wrote them.
            assert_eq!(game.names(player), before, "moment {moment}");
            let heard = game.player(player).heard();
            for (number, name) in heard.iter().filter_map(|heard| heard.from.as_ref()) {
                assert_eq!(before[number], name.as_str());
            }
        }
    }
}

#[test]
fn a_text_for_a_team_waits_only_for_its_readers() {
    for ticks in [14, 20, 26] {
        let network = Network::with_faults(Duration::from_millis(200), 0);
        let mut game = Game::new(network, &["Ann", "Bob", "Ann"]);
        game.say(0, "team", "psst");
        // The server has it after 13 ticks, and the others after 25.
        game.run(ticks);
        game.change_map();
        assert!(ticks == 26 || game.heard(2, "Ann").is_empty());
        game.run(5 * SECOND);
        assert_eq!(game.heard(0, "Ann"), ["psst"]);
        assert_eq!(game.heard(2, "Ann"), ["psst"]);
        assert!(game.player(1).heard().is_empty());
    }
}

#[test]
fn a_server_that_started_anew_knows_nobody() {
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let mut game = Game::new(network, &["Ann", "Bob"]);
    game.say(0, "", "old");
    game.run(SECOND);
    assert_eq!(game.heard(1, "Ann"), ["old"]);
    game.say(1, "", "never sent");

    let endpoint = game.network.endpoint();
    for (name, player) in &mut game.players {
        let mut contact = player.take().unwrap().into_contact();
        contact.server = endpoint.address();
        *player = Some(join(contact, name));
    }
    game.server = new_server(endpoint);
    game.run(SECOND);
    // Its numbers start again with 1.
    assert!(game.player(0).heard().is_empty());
    game.say(0, "", "new");
    game.run(SECOND);
    for player in 0..2 {
        assert_eq!(game.heard(player, "Ann"), ["new"]);
        assert!(game.heard(player, "Bob").is_empty());
    }
}
