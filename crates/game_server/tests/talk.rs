// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players write to each other, and what everyone knows about those who play.

use game_server::{About, Config, Server, Traveler, Traveling};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::*;
use glam::Vec3;
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use recordings::Recording;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::rc::Rc;
use std::time::Duration;
use world::{Channel, EntityType, EntityTypes, PlayerId, PlayerName, Sent, TalkText, Value};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

/// Sends a text on to the player whose number is its channel, or to everyone without one.
/// `points` writes its length beside the name instead. Remembers the name of the first
/// player in its first step with them.
fn chat() -> EntityType {
    EntityType::new("chat", "")
        .state("first", String::new(), "")
        .logic(|world, id| {
            let first = world.get::<String>(id, "first")?;
            if first.is_empty() && !world.players().is_empty() {
                let listed = world.listed(world.players()[0].id);
                let name = listed.map_or("nobody", |listed| listed.name.as_str());
                world.set(id, "first", name.to_string())?;
            }
            while let Some(said) = world.take_said(id)? {
                if said.channel.as_str() == "points" {
                    let points = Value::Number(said.text.as_str().len() as f64);
                    let _ = world.set_column(said.player, "points", Some(points));
                    continue;
                }
                let to = said.channel.as_str().parse().ok();
                world.send_text(Sent {
                    from: Some(said.player),
                    channel: said.channel,
                    text: said.text,
                    to: to.map(|to| vec![PlayerId::from_bits(to)]),
                });
            }
            Ok(())
        })
}

fn map() -> Map {
    let text = b"isotope-map 1
box min -9 -9 -1 max 9 9 0 texture a
spawn at 0 0 0
spawn at 3 0 0
spawn at 0 3 0
spawn at 3 3 0
entity chat
";
    map_text::parse(text).unwrap()
}

fn config(map: &Map) -> Config<'_> {
    let mut entity_types = EntityTypes::default();
    entity_types.register(chat()).unwrap();
    Config {
        map,
        map_name: "test".into(),
        map_checksum: 0,
        max_players: 8,
        entity_types,
    }
}

struct Client {
    endpoint: Endpoint,
    address: SocketAddr,
    session: u64,
    last: u32,
    seen: u32,
    /// Whether it takes texts and says what arrived.
    confirms: bool,
    heard: u32,
    listed: u32,
    /// The number of the first is one more than `asked`.
    asks: VecDeque<TalkAsk>,
    asked: u32,
    texts: Vec<(u32, String, String)>,
    /// Texts that a packet left out.
    lost: u32,
    talked: usize,
    rows: BTreeMap<u8, Row>,
    delays: Vec<(u8, u16)>,
}

struct Game {
    network: Network,
    server: Server,
    now: Duration,
    ticks: u32,
    /// For whoever joins next.
    nonce: u64,
    clients: Vec<Client>,
}

impl Game {
    fn new(network: Network) -> Self {
        let endpoint = Box::new(network.endpoint());
        let server = Server::new(endpoint, physics_classic::BACKEND, config(&map())).unwrap();
        Self {
            network,
            server,
            now: Duration::ZERO,
            ticks: 0,
            nonce: 1,
            clients: Vec::new(),
        }
    }

    /// Returns the place in `clients` of someone new with the address 192.0.2.`host`.
    fn join(&mut self, host: u8, name: &str) -> usize {
        let endpoint = self.network.endpoint();
        let port = endpoint.address().port();
        self.clients.push(Client {
            endpoint,
            address: (Ipv4Addr::new(192, 0, 2, host), port).into(),
            session: 0,
            last: 0,
            seen: 0,
            confirms: true,
            heard: 0,
            listed: 0,
            asks: VecDeque::new(),
            asked: 0,
            texts: Vec::new(),
            lost: 0,
            talked: 0,
            rows: BTreeMap::new(),
            delays: Vec::new(),
        });
        let client = self.clients.len() - 1;
        self.join_again(client, name);
        client
    }

    /// From the same address, as someone whom the server doesn't know.
    fn join_again(&mut self, client: usize, name: &str) {
        assert!(!self.go_on(client, name, None));
        self.step(20);
    }

    /// From the same address, as on another map. Returns whether the server knows them by
    /// this session.
    fn go_on(&mut self, client: usize, name: &str, previous: Option<u64>) -> bool {
        let me = &mut self.clients[client];
        (me.session, me.seen, me.last, me.listed) = (0, 0, 0, 0);
        me.rows.clear();
        let mut is_known = false;
        let hello = ToServer::Hello { nonce: self.nonce };
        let mut packet = hello;
        while self.clients[client].session == 0 {
            self.send(client, &packet);
            self.step(1);
            let me = &mut self.clients[client];
            let mut buffer = [0; MAX_PACKET];
            while let Some((size, _)) = me.endpoint.receive(&mut buffer).unwrap() {
                match ToClient::decode(&buffer[..size]).unwrap() {
                    ToClient::Challenge { nonce, token } => {
                        packet = ToServer::Join {
                            nonce,
                            token,
                            password: String::new(),
                            name: PlayerName::new(name),
                            previous,
                        };
                    }
                    ToClient::Welcome {
                        session, goes_on, ..
                    } => {
                        me.session = session;
                        is_known = goes_on;
                        if !goes_on {
                            (me.heard, me.asked) = (0, 0);
                        }
                    }
                    _ => {}
                }
            }
        }
        is_known
    }

    fn change_map(&mut self) {
        let next = self
            .server
            .change_map(physics_classic::BACKEND, config(&map()));
        next.unwrap();
    }

    /// Two players, and the text "private" from the first that the second has not confirmed
    /// when the map changes. Returns their places and the session of the second.
    fn with_a_waiting_text() -> (Self, [usize; 2], u64) {
        let mut game = Self::new(Network::default());
        let [a, b] = [1, 2].map(|host| game.join(host, "A"));
        game.clients[b].confirms = false;
        game.say(a, "2", "private");
        game.step(20);
        game.change_map();
        game.clients[b].confirms = true;
        let old = game.clients[b].session;
        (game, [a, b], old)
    }

    fn leave(&mut self, client: usize) {
        let session = self.clients[client].session;
        self.send(client, &ToServer::Bye { session });
        self.clients[client].session = 0;
        self.step(20);
    }

    fn send(&self, client: usize, message: &ToServer) {
        let server = (Ipv4Addr::LOCALHOST, 1).into();
        let from = self.clients[client].address;
        self.network.send_from(from, server, &message.encode());
    }

    fn step(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.ticks += 1;
            for index in 0..self.clients.len() {
                let client = &mut self.clients[index];
                if client.session == 0 {
                    continue;
                }
                client.last += 1;
                let input = ToServer::Input {
                    session: client.session,
                    seen: client.seen,
                    last: client.last,
                    commands: vec![Given {
                        command: Command::default(),
                        view: Moment::default(),
                        actions: 0,
                    }],
                };
                let talk = ToServer::Talk {
                    session: client.session,
                    heard: if client.confirms { client.heard } else { 0 },
                    listed: if client.confirms { client.listed } else { 0 },
                    ask: client.asks.front().cloned().map(|a| (client.asked + 1, a)),
                };
                self.send(index, &input);
                if self.ticks.is_multiple_of(4) {
                    self.send(index, &talk);
                }
            }
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            let clients = self.clients.iter_mut();
            clients.filter(|c| c.session != 0).for_each(Client::receive);
        }
    }

    fn say(&mut self, client: usize, channel: &str, text: &str) {
        self.clients[client].asks.push_back(TalkAsk::Say {
            channel: Channel::new(channel).unwrap(),
            text: TalkText::new(text).unwrap(),
        });
    }

    /// The texts that a client got since the last call.
    fn texts(&mut self, client: usize) -> Vec<String> {
        let texts = std::mem::take(&mut self.clients[client].texts);
        texts.into_iter().map(|(.., text)| text).collect()
    }

    fn names(&self, client: usize) -> Vec<&str> {
        let rows = self.clients[client].rows.values();
        rows.map(|row| row.name.as_str()).collect()
    }

    /// The number of a player in the list.
    fn number(&self, client: usize) -> u32 {
        let mut rows = self.clients[client].rows.values();
        rows.find(|row| row.is_you).unwrap().number
    }

    fn mute(&mut self, client: usize, player: u32, is_muted: bool) {
        let ask = TalkAsk::Mute { player, is_muted };
        self.clients[client].asks.push_back(ask);
        self.step(20);
    }

    /// Which of the clients get a text from this one.
    fn heard_by(&mut self, client: usize) -> Vec<usize> {
        self.clients.iter_mut().for_each(|c| c.texts.clear());
        self.say(client, "", "hello");
        self.step(40);
        let clients = self.clients.iter().enumerate();
        let heard = clients.filter(|(_, c)| !c.texts.is_empty());
        heard.map(|(index, _)| index).collect()
    }
}

impl Client {
    fn receive(&mut self) {
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Snapshot { snapshot, .. } => self.seen = self.seen.max(snapshot.tick),
                ToClient::Talked {
                    asked,
                    first,
                    lines,
                    ..
                } => {
                    if asked > self.asked {
                        self.asked = asked;
                        self.asks.pop_front();
                    }
                    self.talked += usize::from(!lines.is_empty());
                    if !self.confirms {
                        continue;
                    }
                    for (number, line) in (first..).zip(lines) {
                        if number > self.heard {
                            self.lost += number - self.heard - 1;
                            self.heard = number;
                            let from = line.from.unwrap();
                            let (name, text) = (from.name.as_str(), line.text.as_str());
                            self.texts.push((from.number, name.into(), text.into()));
                        }
                    }
                }
                ToClient::Rows {
                    after, upto, rows, ..
                } => {
                    if after <= self.listed && upto > self.listed {
                        self.listed = upto;
                        for (place, row) in rows {
                            match row {
                                Some(row) => self.rows.insert(place, row),
                                None => self.rows.remove(&place),
                            };
                        }
                    }
                }
                ToClient::Delays { delays, .. } => self.delays = delays,
                _ => {}
            }
        }
    }
}

#[test]
fn everyone_has_their_own_name_from_the_first_step_on() {
    let mut game = Game::new(Network::default());
    for (host, name) in (1..).zip(["Anna", "anna", "", "Anna 2"]) {
        game.join(host, name);
    }
    for client in 0..4 {
        let names = ["Anna", "anna 2", "Player 1", "Anna 2 2"];
        assert_eq!(game.names(client), names);
    }
    let world = game.server.world();
    let chat = world.ids().next().unwrap();
    assert_eq!(world.get::<String>(chat, "first").unwrap(), "Anna");
    let players = game.server.player_list();
    assert_eq!(players[1].name.as_str(), "anna 2");
}

#[test]
fn someone_who_goes_on_has_a_name_too() {
    let mut game = Game::new(Network::default());
    let player = Traveling {
        held: None,
        item: None,
        yaw: 0.0,
        pitch: 0.0,
        velocity: Vec3::ZERO,
    };
    let traveler = Traveler {
        player: Some(player),
        ..Traveler::default()
    };
    game.server.receive_traveler(traveler, None).unwrap();
    let client = game.join(1, "Anna");
    assert_eq!((game.names(client), game.number(client)), (vec!["Anna"], 1));
    let world = game.server.world();
    let chat = world.ids().next().unwrap();
    assert_eq!(world.get::<String>(chat, "first").unwrap(), "Anna");
}

#[test]
fn rows_change_with_players_and_columns() {
    let mut game = Game::new(Network::default());
    let [a, b] = [1, 2].map(|host| game.join(host, "Anna"));
    assert_eq!([game.number(a), game.number(b)], [1, 2]);
    game.say(b, "points", "1234");
    game.step(20);
    let [four, none] = [
        BTreeMap::from([("points".into(), 4.0.into())]),
        BTreeMap::new(),
    ];
    for client in [a, b] {
        let rows: Vec<_> = game.clients[client].rows.values().collect();
        assert_eq!([&rows[0].columns, &rows[1].columns], [&none, &four]);
    }
    game.leave(a);
    assert_eq!(game.names(b), ["Anna 2"]);
    // Somebody else has the place now.
    game.join(3, "Zoe");
    assert_eq!(game.names(b), ["Zoe", "Anna 2"]);
    assert_eq!(game.clients[b].rows[&0].number, 3);
}

#[test]
fn a_text_reaches_those_whom_logic_chose() {
    let mut game = Game::new(Network::default());
    let [a, b, c] = [1, 2, 3].map(|host| game.join(host, ["A", "B", "C"][host as usize - 1]));
    game.say(a, "2", "psst");
    game.say(a, "", "all");
    game.step(40);
    let got = |text: &str| (1, "A".to_string(), text.to_string());
    assert_eq!(game.clients[b].texts, [got("psst"), got("all")]);
    assert_eq!(game.clients[a].texts, [got("all")]);
    assert_eq!(game.clients[c].texts, [got("all")]);
}

#[test]
fn the_last_words_still_have_a_name() {
    let mut game = Game::new(Network::default());
    let [a, b] = [1, 2].map(|host| game.join(host, "A"));
    game.say(a, "", "bye");
    let ask = game.clients[a].asks[0].clone();
    let session = game.clients[a].session;
    let talk = ToServer::Talk {
        session,
        heard: 0,
        listed: 0,
        ask: Some((1, ask)),
    };
    game.send(a, &talk);
    game.leave(a);
    assert_eq!(game.clients[b].texts, [(1, "A".into(), "bye".into())]);
}

#[test]
fn texts_come_once_and_in_order_although_packets_get_lost() {
    let network = Network::with_faults(Duration::from_millis(60), 30);
    let mut game = Game::new(network);
    let [a, b] = [1, 2].map(|host| game.join(host, "A"));
    let texts: Vec<String> = (0..20).map(|i| format!("text {i}")).collect();
    for text in &texts {
        game.say(a, "2", text);
    }
    game.step(30 * TICKS_PER_SECOND);
    assert_eq!(game.texts(b), texts);
    assert_eq!(game.clients[b].lost, 0);
    assert!(game.texts(a).is_empty());
    assert_eq!(game.names(a), ["A", "A 2"]);
    assert_eq!(game.names(b), ["A", "A 2"]);
    // Both ways, and the time until the next tick.
    let delays = &game.clients[a].delays;
    assert_eq!(delays.len(), 2);
    assert!(
        delays.iter().all(|(_, d)| (120..250).contains(d)),
        "{delays:?}"
    );
    let listed = game.server.world().listed(PlayerId::from_bits(1));
    assert!((0.12..0.25).contains(&listed.unwrap().delay));
}

#[test]
fn too_many_texts_come_later() {
    let mut game = Game::new(Network::default());
    let [a, b] = [1, 2].map(|host| game.join(host, "A"));
    // Whoever has just joined can't write as much yet.
    game.step(4 * TICKS_PER_SECOND);
    for i in 0..12 {
        game.say(a, "2", &format!("text {i}"));
    }
    game.step(2 * TICKS_PER_SECOND);
    let count = game.texts(b).len();
    assert!((5..=7).contains(&count), "{count}");
    game.step(8 * TICKS_PER_SECOND);
    assert_eq!(game.texts(b).len(), 12 - count);
}

#[test]
fn a_flood_of_packets_is_cut_off() {
    let mut game = Game::new(Network::default());
    let [a, b] = [1, 2].map(|host| game.join(host, "A"));
    let session = game.clients[a].session;
    for number in 1..=10 * TICKS_PER_SECOND {
        for part in 0..4 {
            let channel = Channel::new("2").unwrap();
            let text = TalkText::new("x").unwrap();
            let talk = ToServer::Talk {
                session,
                heard: number,
                listed: number,
                ask: Some((4 * number + part, TalkAsk::Say { channel, text })),
            };
            game.send(a, &talk);
        }
        game.step(1);
    }
    let count = game.texts(b).len();
    assert!((5..=16).contains(&count), "{count}");
    assert_eq!(game.server.player_count(), 2);
}

#[test]
fn whom_the_server_mutes_stays_muted() {
    let mut game = Game::new(Network::default());
    let [bad, housemate, other] = [1, 1, 2].map(|host| game.join(host, "A"));
    assert!(!game.server.mute(7, true));
    assert!(game.server.mute(0, true));
    assert!(game.heard_by(bad).is_empty());
    assert_eq!(game.heard_by(housemate), [bad, housemate, other]);
    // A second game doesn't help, before or after the first one ends.
    let second = game.join(1, "New");
    game.leave(bad);
    assert!(game.heard_by(second).is_empty());
    game.join_again(bad, "Newer");
    assert!(game.heard_by(bad).is_empty());
    let muted = game.server.player_list();
    let muted: Vec<bool> = muted.iter().map(|player| player.is_muted).collect();
    assert_eq!(muted, [true, false, false, true]);

    game.server
        .change_map(physics_classic::BACKEND, config(&map()))
        .unwrap();
    for client in [housemate, other, bad] {
        game.join_again(client, "A");
    }
    game.clients[second].session = 0;
    assert!(game.heard_by(bad).is_empty());
    assert_eq!(game.heard_by(housemate), [bad, housemate, other]);
    let place = game.server.player_list();
    let address = game.clients[bad].address;
    let place = place.iter().find(|p| p.address == address).unwrap().number;
    assert!(game.server.mute(place, false));
    assert_eq!(game.heard_by(bad), [bad, housemate, other]);
}

#[test]
fn a_player_mutes_someone_for_themselves() {
    let mut game = Game::new(Network::default());
    let [bad, me, other] = [1, 2, 3].map(|host| game.join(host, "A"));
    let number = game.number(bad);
    game.mute(me, number, true);
    let muted = |game: &Game, client: usize| {
        let rows = game.clients[client].rows.values();
        rows.filter(|row| row.is_muted).count()
    };
    assert_eq!([muted(&game, me), muted(&game, other)], [1, 0]);
    assert_eq!(game.heard_by(bad), [bad, other]);
    game.leave(bad);
    game.join_again(bad, "Good");
    assert_ne!(game.number(bad), number);
    assert_eq!(muted(&game, me), 1);
    assert_eq!(game.heard_by(bad), [bad, other]);

    let number = game.number(bad);
    game.mute(me, number, false);
    assert_eq!(muted(&game, me), 0);
    assert_eq!(game.heard_by(bad), [bad, me, other]);
    // Nobody mutes themselves, or someone who was never there.
    let own = game.number(me);
    game.mute(me, own, true);
    game.mute(me, 99, true);
    assert_eq!(muted(&game, me), 0);

    // It ends when the one who wanted it leaves.
    game.mute(me, number, true);
    game.leave(me);
    game.join_again(me, "A");
    assert_eq!(muted(&game, me), 0);
}

#[test]
fn whoever_never_confirms_loses_the_oldest() {
    let mut game = Game::new(Network::default());
    let [a, b] = [1, 2].map(|host| game.join(host, "A"));
    game.clients[b].confirms = false;
    game.step(TICKS_PER_SECOND);
    game.clients[b].talked = 0;
    for i in 0..80 {
        game.say(a, "2", &format!("text {i}"));
    }
    game.step(80 * TICKS_PER_SECOND);
    // About 5 per second, and one more for each new text.
    let talked = game.clients[b].talked;
    assert!(talked < 500, "{talked}");
    game.clients[b].confirms = true;
    game.step(4 * TICKS_PER_SECOND);
    let last: Vec<String> = (80 - 64..80).map(|i| format!("text {i}")).collect();
    assert_eq!(game.texts(b), last);
    assert_eq!(game.clients[b].lost, 80 - 64);
}

#[test]
fn a_mute_also_holds_for_whoever_came_back_before_it() {
    let mut game = Game::new(Network::default());
    let [bad, housemate, me] = [1, 1, 1].map(|host| game.join(host, "A"));
    let number = game.number(bad);
    game.leave(bad);
    game.join_again(bad, "New");
    // With the number in an old text.
    game.mute(me, number, true);
    assert_eq!(game.heard_by(bad), [bad, housemate]);
    assert_eq!(game.heard_by(housemate), [bad, housemate, me]);
    assert_eq!(game.heard_by(me), [bad, housemate, me]);
}

#[test]
fn mutes_hold_when_the_map_changes_twice_at_once() {
    let mut game = Game::new(Network::default());
    let [bad, housemate, annoying, me] = [1, 1, 2, 3].map(|host| game.join(host, "A"));
    assert!(game.server.mute(0, true));
    let number = game.number(annoying);
    game.mute(me, number, true);
    for _ in 0..2 {
        let next = game
            .server
            .change_map(physics_classic::BACKEND, config(&map()));
        next.unwrap();
    }
    for client in [housemate, annoying, me, bad] {
        game.join_again(client, "A");
    }
    assert!(game.heard_by(bad).is_empty());
    let all = [bad, housemate, annoying, me];
    assert_eq!(game.heard_by(housemate), all);
    assert_eq!(game.heard_by(annoying), all[..3]);
}

#[test]
fn joining_again_does_not_let_anyone_write_more() {
    let mut game = Game::new(Network::default());
    let [a, b] = [1, 2].map(|host| game.join(host, "A"));
    for _ in 0..8 {
        for i in 0..5 {
            game.say(a, "", &format!("text {i}"));
        }
        game.step(20);
        game.clients[a].asks.clear();
        game.leave(a);
        game.join_again(a, "A");
    }
    let most = 8 + (game.ticks / TICKS_PER_SECOND) as usize;
    let count = game.texts(b).len();
    assert!(count <= most, "{count} of {most}");
}

#[test]
fn only_the_same_player_gets_what_waits_for_them() {
    let (mut game, [_, b], old) = Game::with_a_waiting_text();
    // Someone else with the same address, who doesn't know the session.
    for previous in [None, Some(old + 1)] {
        assert!(!game.go_on(b, "A 2", previous));
        game.step(20);
        assert!(game.texts(b).is_empty());
        assert_eq!(game.number(b), if previous.is_none() { 3 } else { 4 });
        // Nor do they get the name.
        assert_eq!(game.names(b), ["A 2 2"]);
        game.leave(b);
    }
    // And someone who does, but with another address.
    let stranger = game.join(3, "C");
    game.leave(stranger);
    assert!(!game.go_on(stranger, "C", Some(old)));

    assert!(game.go_on(b, "A", Some(old)));
    game.step(20);
    assert_eq!(game.texts(b), ["private"]);
    assert_eq!(game.number(b), 2);
    assert!(game.names(b).contains(&"A 2"));
    // Only once.
    game.leave(b);
    assert!(!game.go_on(b, "A", Some(old)));
}

#[test]
fn texts_wait_for_half_a_minute() {
    for (seconds, is_kept) in [(29, true), (31, false)] {
        let (mut game, [_, b], old) = Game::with_a_waiting_text();
        game.clients
            .iter_mut()
            .for_each(|client| client.session = 0);
        game.step(seconds * TICKS_PER_SECOND);
        assert_eq!(game.go_on(b, "A", Some(old)), is_kept);
        game.step(20);
        assert_eq!(game.texts(b).len(), usize::from(is_kept));
    }
}

#[test]
fn whoever_never_heard_of_a_map_in_between_goes_on_too() {
    let (mut game, [_, b], old) = Game::with_a_waiting_text();
    for _ in 0..8 {
        // They don't even get the answer.
        assert!(game.go_on(b, "A", Some(old)));
        game.change_map();
    }
    // An old request to join comes late, and then the real one with what it knows.
    let last = game.clients[b].session;
    assert!(game.go_on(b, "A", Some(old)));
    game.clients[b].session = 0;
    game.step(3 * TICKS_PER_SECOND);
    game.nonce += 1;
    assert!(game.go_on(b, "A", Some(last)));
    game.step(20);
    assert_eq!(game.texts(b), ["private"]);
}

#[test]
fn what_arrived_just_before_the_change_still_reaches_its_readers() {
    let mut game = Game::new(Network::default());
    let [a, b] = [1, 2].map(|host| game.join(host, "A"));
    game.say(a, "2", "psst");
    let talk = ToServer::Talk {
        session: game.clients[a].session,
        heard: 0,
        listed: 0,
        ask: Some((1, game.clients[a].asks[0].clone())),
    };
    game.send(a, &talk);
    // Too soon for a tick.
    game.server.update(game.now + Duration::from_micros(1));
    game.change_map();
    // On this map, they get the ids of each other.
    for client in [b, a] {
        let old = game.clients[client].session;
        assert!(game.go_on(client, "A", Some(old)));
    }
    game.step(40);
    assert_eq!(game.texts(b), ["psst"]);
    assert!(game.texts(a).is_empty());
}

#[test]
fn a_text_for_everyone_waits_for_those_who_are_still_on_the_way() {
    let mut game = Game::new(Network::default());
    let [a, b, c] = [1, 2, 3].map(|host| game.join(host, "A"));
    let number = game.number(a);
    game.mute(c, number, true);
    game.change_map();
    let old = [a, b, c].map(|client| game.clients[client].session);
    [b, c]
        .iter()
        .for_each(|client| game.clients[*client].session = 0);
    assert!(game.go_on(a, "A", Some(old[a])));
    game.say(a, "", "hello");
    // Only for themselves, which the others must not get.
    game.say(a, "1", "private");
    game.step(40);
    for client in [b, c] {
        assert!(game.go_on(client, "A", Some(old[client])));
    }
    game.step(40);
    assert_eq!(game.texts(a), ["hello", "private"]);
    assert_eq!(game.texts(b), ["hello"]);
    assert!(game.texts(c).is_empty());
}

#[test]
fn an_old_text_still_leads_to_who_wrote_it() {
    let mut game = Game::new(Network::default());
    let [gone, me, bad] = [1, 2, 3].map(|host| game.join(host, "A"));
    let numbers = [gone, bad].map(|client| game.number(client));
    game.leave(gone);
    game.change_map();
    // In another order, so that logic gives the same id to someone else.
    for client in [bad, me] {
        let old = game.clients[client].session;
        assert!(game.go_on(client, "A", Some(old)));
        game.step(20);
    }
    for number in numbers {
        game.mute(me, number, true);
    }
    game.join_again(gone, "New");
    assert_eq!(game.heard_by(gone), [gone, bad]);
    assert_eq!(game.heard_by(bad), [gone, bad]);
    assert_eq!(game.heard_by(me), [gone, me, bad]);
}

/// A file in memory.
#[derive(Clone, Default)]
struct File(Rc<RefCell<Vec<u8>>>);

impl Write for File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_recording_of_the_next_map_needs_nothing_of_the_last_one() {
    let mut game = Game::new(Network::default());
    let players = [1, 2, 3].map(|host| game.join(host, ["", "A", ""][host as usize - 1]));
    game.change_map();
    let (file, about) = (
        File::default(),
        About {
            content: 0,
            has_talk: true,
        },
    );
    game.server.record(Box::new(file.clone()), about).unwrap();
    // Logic remembers the name of the first, which the server would now choose for another.
    for client in players.into_iter().rev() {
        let old = game.clients[client].session;
        assert!(game.go_on(client, ["", "A", ""][client], Some(old)));
        game.say(client, "", "hello");
        game.step(20);
    }
    assert_eq!(game.names(0), ["Player 2", "A", "Player 1"]);
    game.step(2 * TICKS_PER_SECOND);
    game.change_map();

    let mut replay = Game::new(Network::default());
    let bytes = file.0.take();
    replay
        .server
        .replay(Recording::read(bytes).unwrap())
        .unwrap();
    replay.step(6 * TICKS_PER_SECOND);
    let progress = replay.server.progress().unwrap();
    assert!(progress.has_ended() && progress.tick > 2 * TICKS_PER_SECOND);
    assert_eq!(progress.difference, None);
    let world = replay.server.world();
    let chat = world.ids().next().unwrap();
    assert_eq!(world.get::<String>(chat, "first").unwrap(), "Player 2");
}

#[test]
fn whoever_leaves_to_download_the_map_has_ten_minutes() {
    for (seconds, is_kept) in [(590, true), (610, false)] {
        let (mut game, [a, b], old) = Game::with_a_waiting_text();
        game.clients[a].session = 0;
        assert!(game.go_on(b, "A", Some(old)));
        // They have not played yet.
        game.leave(b);
        // Another connection of the same computer.
        let endpoint = game.network.endpoint();
        game.clients[b].address.set_port(endpoint.address().port());
        game.clients[b].endpoint = endpoint;
        game.now += Duration::from_secs(seconds);
        assert_eq!(game.go_on(b, "A", Some(old)), is_kept);
        game.step(20);
        assert_eq!(game.texts(b).len(), usize::from(is_kept));
    }
}

#[test]
fn mutes_hold_after_a_download() {
    let mut game = Game::new(Network::default());
    let [housemate, me, bad] = [1, 2, 1].map(|host| game.join(host, "A"));
    let number = game.number(bad);
    game.mute(me, number, true);
    assert!(game.server.mute(2, true));
    game.change_map();
    let all = [housemate, me, bad];
    let old = all.map(|client| game.clients[client].session);
    all.iter()
        .for_each(|client| game.clients[*client].session = 0);
    for (client, old) in all.into_iter().zip(old) {
        assert!(game.go_on(client, "A", Some(old)));
        game.leave(client);
        let endpoint = game.network.endpoint();
        let port = endpoint.address().port();
        game.clients[client].address.set_port(port);
        game.clients[client].endpoint = endpoint;
        assert!(game.go_on(client, "A", Some(old)));
        game.step(20);
    }
    assert!(game.heard_by(bad).is_empty());
    assert_eq!(game.heard_by(housemate), all);
    let rows = game.clients[me].rows.values();
    let muted: Vec<u32> = rows
        .filter(|row| row.is_muted)
        .map(|row| row.number)
        .collect();
    assert_eq!(muted, [number]);
}

#[test]
fn mutes_hold_for_whoever_is_on_the_way_for_long() {
    let mut game = Game::new(Network::default());
    let all = [1, 1, 2].map(|host| game.join(host, "A"));
    let [bad, housemate, other] = all;
    assert!(game.server.mute(0, true));
    let old = all.map(|client| game.clients[client].session);
    for client in all {
        game.clients[client].session = 0;
    }
    // Longer than it takes until someone counts as silent.
    for _ in 0..2 {
        game.change_map();
        game.step(12 * TICKS_PER_SECOND);
    }
    for client in all {
        assert!(game.go_on(client, "A", Some(old[client])));
    }
    assert!(game.heard_by(bad).is_empty());
    assert_eq!(game.heard_by(housemate), [bad, housemate, other]);
}

#[test]
fn a_stranger_with_the_address_of_someone_on_the_way_ends_no_mutes() {
    let mut game = Game::new(Network::default());
    let [bad, me, other] = [1, 2, 2].map(|host| game.join(host, "A"));
    let number = game.number(bad);
    game.mute(me, number, true);
    assert!(game.server.mute(other, true));
    let old = [bad, me, other].map(|client| game.clients[client].session);
    game.change_map();
    // Such as by a request to join that comes late.
    game.clients[other].session = 0;
    let asked = game.clients[me].asked;
    assert!(!game.go_on(me, "B", None));
    game.leave(me);
    game.clients[me].asked = asked;
    for client in [bad, me, other] {
        assert!(game.go_on(client, "A", Some(old[client])));
    }
    assert_eq!(game.heard_by(bad), [bad, other]);
    assert_eq!(game.heard_by(me), [bad, me, other]);
    assert!(game.heard_by(other).is_empty());
}

#[test]
fn a_recording_has_the_name_of_someone_new_beside_those_on_the_way() {
    let mut game = Game::new(Network::default());
    game.join(1, "");
    game.change_map();
    let file = File::default();
    let about = About {
        content: 0,
        has_talk: true,
    };
    game.server.record(Box::new(file.clone()), about).unwrap();
    game.clients[0].session = 0;
    // The server still keeps the name "Player 1".
    let new = game.join(2, "");
    assert_eq!(game.names(new), ["Player 2"]);
    game.step(2 * TICKS_PER_SECOND);
    game.change_map();

    let mut replay = Game::new(Network::default());
    let recording = Recording::read(file.0.take()).unwrap();
    replay.server.replay(recording).unwrap();
    replay.step(4 * TICKS_PER_SECOND);
    assert_eq!(replay.server.progress().unwrap().difference, None);
    let world = replay.server.world();
    let chat = world.ids().next().unwrap();
    assert_eq!(world.get::<String>(chat, "first").unwrap(), "Player 2");
}
