// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What whoever runs a server can do about its players.

use game_server::{Ban, BanError, Config, Download, Server, TextError};
use game_shared::protocol::*;
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, SystemTime};
use world::EffectKind;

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

fn address(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn a_password_keeps_out_whoever_does_not_know_it() {
    let mut game = Game::new();
    game.server.set_password(Some("open sesame")).unwrap();
    let mut guest = game.client(1);
    // Nobody knows before the first time, so this is no guess.
    for nonce in 1..=6 {
        let answer = guest.join(&mut game, nonce, "");
        assert_eq!(answer, refused(nonce, Refusal::Password));
    }
    for nonce in 7..=11 {
        let answer = guest.join(&mut game, nonce, "sesame");
        assert_eq!(answer, refused(nonce, Refusal::WrongPassword));
    }
    let answer = guest.join(&mut game, 12, "open sesame");
    assert_eq!(answer, refused(12, Refusal::Wait));
    assert_eq!(game.server.player_count(), 0);

    let mut friend = game.client(2);
    let first = session(friend.join(&mut game, 1, "open sesame"));
    // The welcome got lost, and the password changed meanwhile.
    game.server.set_password(Some("another")).unwrap();
    assert_eq!(session(friend.join(&mut game, 1, "open sesame")), first);
    game.server.set_password(None).unwrap();
    session(game.client(3).join(&mut game, 1, ""));
    assert_eq!(game.server.player_count(), 2);
}

/// Until the answer arrives, the client repeats its packet.
#[test]
fn a_mistake_over_a_slow_connection_is_one_guess() {
    let mut game = Game::new();
    game.server.set_password(Some("open sesame")).unwrap();
    let mut guest = game.client(1);
    for nonce in 1..=3 {
        let token = guest.token(&mut game, nonce);
        let password = "sesame".into();
        let join = ToServer::Join {
            nonce,
            token,
            password,
            name: None,
            previous: None,
        };
        for _ in 0..4 {
            guest.send(&join);
        }
        game.step();
        let wrong = refused(nonce, Refusal::WrongPassword);
        assert_eq!(guest.receive(), vec![wrong; 4]);
    }
    session(guest.join(&mut game, 4, "open sesame"));
}

#[test]
fn names_and_passwords_that_nobody_could_use_are_refused() {
    let mut game = Game::new();
    let server = &mut game.server;
    let long = "x".repeat(65);
    assert_eq!(server.set_password(Some("")), Err(TextError::Empty));
    for (text, error) in [
        (&*long, TextError::TooLong(64)),
        ("a\nb", TextError::ControlCharacter),
    ] {
        assert_eq!(server.set_password(Some(text)), Err(error));
        assert_eq!(server.set_name(text.into()), Err(error));
    }
    server.set_name("Café".into()).unwrap();
    let answer = game.client(1).join(&mut game, 1, "");
    assert!(matches!(answer, ToClient::Welcome { server, .. } if server == "Café"));
}

#[test]
fn a_kicked_player_has_to_go_and_can_come_back() {
    let mut game = Game::new();
    let mut players = [1, 2].map(|host| game.client(host));
    let sessions = players
        .each_mut()
        .map(|player| session(player.join(&mut game, 1, "")));
    for _ in 0..60 {
        game.step();
    }
    let list = game.server.player_list();
    let known: Vec<_> = list.iter().map(|p| (p.number, p.address)).collect();
    assert_eq!(known, [(0, players[0].address), (1, players[1].address)]);
    // The second joined two steps later.
    assert_eq!(list[0].playing, list[1].playing + 2 * TICK);
    assert_eq!(list[1].playing, 60 * TICK);
    assert_eq!(list[1].silent, 60 * TICK);

    assert!(game.server.kick(1));
    assert!(!game.server.kick(1) && !game.server.kick(99));
    let bye = ToClient::Bye {
        session: sessions[1],
        reason: Farewell::Kicked,
    };
    assert_eq!(players[1].receive().last(), Some(&bye));
    assert_eq!(game.server.player_count(), 1);
    session(players[1].join(&mut game, 2, ""));
}

#[test]
fn banned_people_can_neither_play_nor_download() {
    let mut game = Game::new();
    let offer = Offer {
        sha256: [1; 32],
        size: 1,
        name: "Game".into(),
        version: "1".into(),
        author: String::new(),
        license: String::new(),
    };
    let bytes = [7].into();
    game.server.offer(Download { offer, bytes }, 1_000_000);
    let (mut cheater, mut other) = (game.client(1), game.client(2));
    let playing = session(cheater.join(&mut game, 1, ""));
    session(other.join(&mut game, 1, ""));

    let forever = Ban {
        address: cheater.address.ip(),
        until: None,
    };
    assert_eq!(game.server.ban(forever), Ok(1));
    let bye = ToClient::Bye {
        session: playing,
        reason: Farewell::Banned,
    };
    assert_eq!(cheater.receive().last(), Some(&bye));
    let answer = cheater.join(&mut game, 2, "");
    assert_eq!(answer, refused(2, Refusal::Banned));
    let mut asks = |client: &mut Client| {
        let token = client.token(&mut game, 3);
        client.send(&ToServer::AskOffer { nonce: 3, token });
        game.step();
        let answers = client.receive().into_iter();
        answers
            .filter(|answer| matches!(answer, ToClient::Offer { .. }))
            .count()
    };
    assert_eq!((asks(&mut cheater), asks(&mut other)), (0, 1));
    assert_eq!(game.server.player_count(), 1);

    assert!(game.server.unban(cheater.address.ip()));
    assert!(!game.server.unban(cheater.address.ip()));
    session(cheater.join(&mut game, 4, ""));
    // As after a restart.
    game.server.set_bans(vec![forever]).unwrap();
    assert_eq!(game.server.player_count(), 1);
}

#[test]
fn a_ban_ends_and_covers_a_whole_connection_but_never_this_computer() {
    let mut game = Game::new();
    let server = &mut game.server;
    let now = SystemTime::now();
    let hour = Duration::from_secs(3600);
    let ban = |text, until| Ban {
        address: address(text),
        until,
    };
    let over = ban("192.0.2.1", Some(now - hour));
    let later = ban("192.0.2.2", Some(now + hour));
    let home = ban("2001:db8::1234", None);
    server.set_bans(vec![over, later, home]).unwrap();
    assert_eq!(server.bans(), [later, ban("2001:db8::", None)]);
    for here in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
        let here = ban(here, None);
        assert_eq!(server.ban(here), Err(BanError));
        assert_eq!(server.set_bans(vec![here]), Err(BanError));
    }
    assert_eq!(server.bans().len(), 2, "nothing changed");
    // It has the same first half as `::1`.
    server.ban(ban("::2", None)).unwrap();

    session(game.client(1).join(&mut game, 1, ""));
    let answer = game.client(2).join(&mut game, 1, "");
    assert_eq!(answer, refused(1, Refusal::Banned));
    let mut neighbor = game.client(0);
    neighbor.address.set_ip(address("2001:db8::9"));
    let answer = neighbor.join(&mut game, 1, "");
    assert_eq!(answer, refused(1, Refusal::Banned));
    let mut local = game.client(0);
    local.address.set_ip(address("::1"));
    session(local.join(&mut game, 1, ""));
}

#[test]
fn a_message_reaches_everyone() {
    let mut game = Game::new();
    let mut players = [1, 2].map(|host| game.client(host));
    for player in &mut players {
        session(player.join(&mut game, 1, ""));
    }
    assert!(game.server.say("").is_err());
    assert!(game.server.say(&"x".repeat(201)).is_err());
    game.server.say("The server restarts soon").unwrap();
    for _ in 0..4 {
        game.step();
    }
    for player in &mut players {
        let shown = player.receive().into_iter().find_map(|message| {
            let ToClient::Effects { effects, .. } = message else {
                return None;
            };
            Some(effects[0].effect.kind().clone())
        });
        let text = "The server restarts soon".into();
        assert_eq!(shown, Some(EffectKind::Message(text)));
    }
}
