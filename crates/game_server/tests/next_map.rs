// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A server goes on with another map.

use game_server::{Ban, Config, Server, SetupError};
use game_shared::protocol::*;
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;
use world::Value;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

struct Game {
    network: Network,
    server: Server,
    now: Duration,
}

fn map(text: &str) -> Map {
    let text = format!("isotope-map 1\nbox min -90 -90 -1 max 90 90 0 texture a\n{text}");
    map_text::parse(text.as_bytes()).unwrap()
}

fn config<'a>(map: &'a Map, name: &str) -> Config<'a> {
    Config {
        map,
        map_name: name.into(),
        map_checksum: 0,
        max_players: 8,
        entity_types: Default::default(),
    }
}

impl Game {
    fn new() -> Self {
        let network = Network::default();
        let endpoint = Box::new(network.endpoint());
        let map = map("spawn at 0 0 0");
        let config = config(&map, "first");
        Self {
            server: Server::new(endpoint, physics_classic::BACKEND, config).unwrap(),
            network,
            now: Duration::ZERO,
        }
    }

    fn step(&mut self) {
        self.now += TICK;
        self.server.update(self.now);
    }

    /// Someone with the address 192.0.2.`host`.
    fn client(&self, host: u8) -> Client {
        let endpoint = self.network.endpoint();
        Client {
            address: (Ipv4Addr::new(192, 0, 2, host), endpoint.address().port()).into(),
            server: self.server_address(),
            network: self.network.clone(),
            endpoint,
        }
    }

    /// The first endpoint.
    fn server_address(&self) -> SocketAddr {
        (Ipv4Addr::LOCALHOST, 1).into()
    }
}

struct Client {
    network: Network,
    endpoint: Endpoint,
    address: SocketAddr,
    server: SocketAddr,
}

impl Client {
    fn send(&self, message: &ToServer) {
        let packet = message.encode();
        self.network.send_from(self.address, self.server, &packet);
    }

    fn receive(&mut self) -> Vec<ToClient> {
        let mut buffer = [0; MAX_PACKET];
        let mut messages = Vec::new();
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            messages.push(ToClient::decode(&buffer[..size]).unwrap());
        }
        messages
    }

    fn token(&mut self, game: &mut Game, nonce: u64) -> u64 {
        self.send(&ToServer::Hello { nonce });
        game.step();
        let token = self.receive().into_iter().find_map(|m| match m {
            ToClient::Challenge { token, .. } => Some(token),
            _ => None,
        });
        token.unwrap()
    }

    /// What the server answers first.
    fn join(&mut self, game: &mut Game, nonce: u64, password: &str) -> ToClient {
        let token = self.token(game, nonce);
        let password = password.into();
        let join = ToServer::Join {
            nonce,
            token,
            password,
            name: None,
            previous: None,
        };
        self.send(&join);
        game.step();
        let answer = self.receive().into_iter().next().unwrap();
        if let ToClient::Refused { .. } = answer {
            assert!(answer.encode().len() < join.encode().len());
        }
        answer
    }
}

fn refused(nonce: u64, reason: Refusal) -> ToClient {
    ToClient::Refused { nonce, reason }
}

fn session(answer: ToClient) -> u64 {
    match answer {
        ToClient::Welcome { session, .. } => session,
        other => panic!("no welcome: {other:?}"),
    }
}

fn next(game: &mut Game) -> Result<(), SetupError> {
    let map = map("spawn at 30 0 0");
    let config = config(&map, "second");
    game.server.change_map(physics_classic::BACKEND, config)
}

#[test]
fn players_follow_to_the_next_map_from_the_same_address() {
    let mut game = Game::new();
    game.server.keep("chapter", Value::Number(3.0)).unwrap();
    let mut players = [1, 2].map(|host| game.client(host));
    let sessions = players
        .each_mut()
        .map(|player| session(player.join(&mut game, 1, "")));
    next(&mut game).unwrap();
    assert_eq!(game.server.player_count(), 0);
    for (player, session) in players.iter_mut().zip(sessions) {
        let reason = Farewell::NextMap;
        let bye = ToClient::Bye { session, reason };
        assert_eq!(player.receive().last(), Some(&bye));
    }
    for player in &mut players {
        let answer = player.join(&mut game, 2, "");
        assert!(matches!(answer, ToClient::Welcome { map, .. } if map == "second"));
    }
    game.step();
    game.step();
    let snapshot = players[0].receive().into_iter().find_map(|m| match m {
        ToClient::Snapshot { snapshot, .. } => Some(snapshot),
        _ => None,
    });
    assert_eq!(snapshot.unwrap().you.position.x, 30.0);
    let kept = game.server.world().kept().get("chapter");
    assert_eq!(kept, Some(&Value::Number(3.0)));
}

#[test]
fn what_is_not_about_the_map_stays() {
    let mut game = Game::new();
    let banned = Ban {
        address: Ipv4Addr::new(192, 0, 2, 1).into(),
        until: None,
    };
    game.server.set_name("Ours".into()).unwrap();
    game.server.set_password(Some("right")).unwrap();
    game.server.set_places_per_address(Some(1));
    game.server.ban(banned).unwrap();
    game.server.allow_cheats(true);
    let mut guesser = game.client(2);
    for nonce in 1..=5 {
        let answer = guesser.join(&mut game, nonce, "wrong");
        assert_eq!(answer, refused(nonce, Refusal::WrongPassword));
    }
    next(&mut game).unwrap();

    let answer = game.client(1).join(&mut game, 1, "right");
    assert_eq!(answer, refused(1, Refusal::Banned));
    let answer = guesser.join(&mut game, 6, "right");
    assert_eq!(answer, refused(6, Refusal::Wait));
    let answer = game.client(3).join(&mut game, 1, "right");
    let ToClient::Welcome {
        server,
        allows_cheats: true,
        ..
    } = answer
    else {
        panic!("{answer:?}");
    };
    assert_eq!(server, "Ours");
    let answer = game.client(3).join(&mut game, 1, "right");
    assert_eq!(answer, refused(1, Refusal::Full));
}

#[test]
fn a_map_that_does_not_work_leaves_the_game_alone() {
    let mut game = Game::new();
    let mut player = game.client(1);
    let session = session(player.join(&mut game, 1, ""));
    let mut bad = map("spawn at 0 0 0");
    bad.spawns.clear();
    let result = game
        .server
        .change_map(physics_classic::BACKEND, config(&bad, "bad"));
    assert!(matches!(result, Err(SetupError::NoSpawn)));
    assert_eq!(game.server.map().0, "first");
    game.step();
    game.step();
    let theirs = |message: &ToClient| matches!(message, ToClient::Snapshot { session: s, .. } if *s == session);
    let messages = player.receive();
    assert!(!messages.is_empty() && messages.iter().all(theirs));
}

fn input(session: u64) -> ToServer {
    ToServer::Input {
        session,
        seen: 0,
        last: 1,
        commands: Vec::new(),
    }
}

/// How many goodbyes to this session arrived, and nothing else.
fn goodbyes(player: &mut Client, session: u64) -> usize {
    let reason = Farewell::NextMap;
    let messages = player.receive();
    for message in &messages {
        assert_eq!(*message, ToClient::Bye { session, reason });
    }
    messages.len()
}

/// Whether the server takes this many of these for a flood of packets that mean nothing.
fn is_flood(game: &mut Game, player: &Client, message: &ToServer) -> bool {
    (0..10).for_each(|_| player.send(message));
    game.now += TICK;
    game.server.update(game.now) <= Duration::from_millis(1)
}

#[test]
fn whoever_missed_the_goodbye_hears_it_again_but_not_too_often() {
    let mut game = Game::new();
    let mut player = game.client(1);
    let session = session(player.join(&mut game, 1, ""));
    next(&mut game).unwrap();
    // The goodbyes get lost, and another map comes at once.
    player.receive();
    next(&mut game).unwrap();
    assert!(!is_flood(&mut game, &player, &input(session)));
    assert_eq!(goodbyes(&mut player, session), 1);
    for _ in 0..120 {
        player.send(&input(session));
        game.step();
    }
    let heard = goodbyes(&mut player, session);
    assert!((6..=9).contains(&heard), "{heard} in two seconds");

    // Nobody else learns anything, and it has an end.
    let mut stranger = game.client(2);
    game.now += Duration::from_secs(1);
    assert!(is_flood(&mut game, &stranger, &input(session)));
    assert_eq!(stranger.receive(), []);
    game.now += Duration::from_secs(2);
    assert!(is_flood(&mut game, &player, &input(session + 1)));
    assert_eq!(player.receive(), []);
    game.now += Duration::from_secs(8);
    assert!(is_flood(&mut game, &player, &input(session)));
    assert_eq!(player.receive(), []);
}

#[test]
fn whoever_has_joined_again_hears_no_more_goodbyes() {
    let mut game = Game::new();
    let mut player = game.client(1);
    let old = session(player.join(&mut game, 1, ""));
    next(&mut game).unwrap();
    player.receive();
    session(player.join(&mut game, 2, ""));
    player.receive();
    player.send(&input(old));
    game.step();
    game.step();
    let messages = player.receive();
    let is_bye = |message: &ToClient| matches!(message, ToClient::Bye { .. });
    assert!(!messages.is_empty() && !messages.iter().any(is_bye));
}
