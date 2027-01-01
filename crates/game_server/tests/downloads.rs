// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Downloads the game from a real server, on a network inside this test.

use game_server::{Config, Download, Server};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::*;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// More than any test here takes from it.
const PLENTY: u32 = 100 << 20;

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
}

impl Game {
    fn new(max_players: usize) -> Self {
        let map = map_text::parse(
            b"isotope-map 1\nbox min -90 -90 -1 max 90 90 0 texture a\nspawn at 0 0 0",
        )
        .unwrap();
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players,
            entity_types: Default::default(),
        };
        Self {
            network,
            server: Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap(),
            address,
            now: Duration::ZERO,
        }
    }

    /// Offers a file of this size, and returns it.
    fn offer(&mut self, size: usize, per_second: u32) -> (Offer, Vec<u8>) {
        let file: Vec<u8> = (0..size).map(|i| (i * 7 + i / 1024) as u8).collect();
        let offer = offer(size);
        let download = Download {
            offer: offer.clone(),
            bytes: file.clone().into(),
        };
        self.server.offer(download, per_second);
        (offer, file)
    }

    fn step(&mut self) {
        self.now += TICK;
        self.server.update(self.now);
    }

    /// Someone at the address 198.51.100.`number`, with a valid token.
    fn client(&mut self, number: u8) -> Client {
        let endpoint = self.network.endpoint();
        let mut client = Client {
            address: (
                Ipv4Addr::new(198, 51, 100, number),
                endpoint.address().port(),
            )
                .into(),
            network: self.network.clone(),
            server: self.address,
            endpoint,
            token: 0,
        };
        let answers = client.ask(self, &ToServer::Hello { nonce: 1 });
        let [ToClient::Challenge { token, .. }] = answers[..] else {
            panic!("no challenge: {answers:?}");
        };
        client.token = token;
        client
    }
}

fn offer(size: usize) -> Offer {
    Offer {
        sha256: [3; 32],
        size: size as u64,
        name: "Game".into(),
        version: "1.0".into(),
        author: "Someone".into(),
        license: "MIT".into(),
    }
}

struct Client {
    network: Network,
    endpoint: Endpoint,
    address: SocketAddr,
    server: SocketAddr,
    token: u64,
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

    /// Sends this and returns the answers. No time passes.
    fn ask(&mut self, game: &mut Game, message: &ToServer) -> Vec<ToClient> {
        self.send(message);
        game.server.update(game.now);
        self.receive()
    }

    fn ask_offer(&self) -> ToServer {
        ToServer::AskOffer {
            nonce: 1,
            token: self.token,
        }
    }

    fn fetch(&self, offer: &Offer, first: u32, wanted: u64) -> ToServer {
        ToServer::Fetch {
            nonce: 1,
            token: self.token,
            id: offer.id(),
            first,
            wanted,
        }
    }

    fn join(&mut self, game: &mut Game) -> ToClient {
        let token = self.token;
        let mut answers = self.ask(
            game,
            &ToServer::Join {
                nonce: 1,
                token,
                password: String::new(),
                name: None,
                previous: None,
            },
        );
        answers.remove(0)
    }
}

fn answer(offer: Option<Offer>) -> ToClient {
    ToClient::Offer { nonce: 1, offer }
}

/// The numbers of the pieces.
fn indices(answers: &[ToClient]) -> Vec<u32> {
    let index = |answer: &ToClient| match answer {
        ToClient::Piece { index, .. } => *index,
        other => panic!("not a piece: {other:?}"),
    };
    answers.iter().map(index).collect()
}

#[test]
fn a_server_that_offers_nothing_says_so() {
    let mut game = Game::new(1);
    let mut client = game.client(1);
    let ask = client.ask_offer();
    assert_eq!(client.ask(&mut game, &ask), [answer(None)]);
    let fetch = client.fetch(&offer(1), 0, 1);
    assert_eq!(client.ask(&mut game, &fetch), [answer(None)]);
}

#[test]
fn a_whole_file_arrives_without_a_place_in_the_game() {
    let mut game = Game::new(1);
    let mut player = game.client(1);
    assert!(matches!(player.join(&mut game), ToClient::Welcome { .. }));
    let mut client = game.client(2);
    let refusal = client.join(&mut game);
    assert!(matches!(refusal, ToClient::Refused { .. }), "{refusal:?}");

    let (offer, file) = game.offer(100 * PIECE_BYTES + 5, PLENTY);
    let ask = client.ask_offer();
    assert_eq!(client.ask(&mut game, &ask), [answer(Some(offer.clone()))]);
    let mut pieces = vec![None; offer.pieces() as usize];
    for first in [0, 64] {
        let fetch = client.fetch(&offer, first, u64::MAX);
        for piece in client.ask(&mut game, &fetch) {
            let ToClient::Piece {
                nonce: 1,
                id,
                index,
                bytes,
            } = piece
            else {
                panic!("not a piece: {piece:?}");
            };
            assert_eq!(id, offer.id());
            assert_eq!(pieces[index as usize].replace(bytes), None);
        }
    }
    let arrived: Vec<Vec<u8>> = pieces.into_iter().map(Option::unwrap).collect();
    assert_eq!(arrived.last().unwrap().len(), 5);
    assert!(arrived.concat() == file);
    assert_eq!(game.server.player_count(), 1);
}

#[test]
fn only_pieces_that_exist_and_are_wanted_are_sent() {
    let mut game = Game::new(1);
    let (offer, _) = game.offer(10 * PIECE_BYTES, PLENTY);
    let mut client = game.client(1);
    for (first, wanted, expected) in [
        (2, 0b1101, vec![2, 4, 5]),
        (8, u64::MAX, vec![8, 9]),
        (0, 0, vec![]),
        (10, u64::MAX, vec![]),
        (u32::MAX - 1, u64::MAX, vec![]),
    ] {
        let fetch = client.fetch(&offer, first, wanted);
        assert_eq!(indices(&client.ask(&mut game, &fetch)), expected);
    }
}

#[test]
fn a_wrong_or_old_token_gets_nothing_and_a_wrong_id_the_offer() {
    let mut game = Game::new(1);
    let (offer, _) = game.offer(1, PLENTY);
    let mut client = game.client(1);
    let (ask, fetch) = (client.ask_offer(), client.fetch(&offer, 0, 1));
    let old = Offer {
        sha256: [4; 32],
        ..offer.clone()
    };
    let fetch_old = client.fetch(&old, 0, 1);
    let answers = client.ask(&mut game, &fetch_old);
    assert_eq!(answers, [answer(Some(offer.clone()))]);

    client.token ^= 1;
    for wrong in [client.ask_offer(), client.fetch(&offer, 0, 1)] {
        assert_eq!(client.ask(&mut game, &wrong), []);
    }
    client.token ^= 1;
    let mut thief = game.client(2);
    assert_eq!(thief.ask(&mut game, &fetch), [], "it is for one address");

    game.now += Duration::from_secs(20);
    for old in [ask, fetch] {
        assert_eq!(client.ask(&mut game, &old), []);
    }
}

#[test]
fn long_texts_are_cut_between_letters() {
    let mut game = Game::new(1);
    let mut long = offer(1);
    long.name = "é".repeat(150);
    long.author = format!("a{}", "é".repeat(150));
    let bytes = [1].into();
    game.server.offer(Download { offer: long, bytes }, PLENTY);
    let mut client = game.client(1);
    let ask = client.ask_offer();
    let answers = client.ask(&mut game, &ask);
    let [ToClient::Offer { offer: Some(o), .. }] = &answers[..] else {
        panic!("no offer: {answers:?}");
    };
    assert_eq!(o.name, "é".repeat(100));
    assert_eq!(o.author, format!("a{}", "é".repeat(99)));
}

/// How many pieces each of these clients gets in three seconds, if all want as many as
/// they can get.
fn greedy(clients: u8, per_second: u32) -> Vec<usize> {
    let mut game = Game::new(1);
    let (offer, _) = game.offer(64 * PIECE_BYTES, per_second);
    let mut clients: Vec<Client> = (1..=clients).map(|n| game.client(n)).collect();
    let mut counts = vec![0; clients.len()];
    let end = game.now + Duration::from_secs(3);
    while game.now < end {
        for client in &clients {
            client.send(&client.fetch(&offer, 0, u64::MAX));
        }
        let wait = game.server.update(game.now);
        for (client, count) in clients.iter_mut().zip(&mut counts) {
            let pieces = indices(&client.receive()).len();
            assert!(pieces == 0 || wait <= Duration::from_millis(4));
            *count += pieces;
        }
        game.now += Duration::from_millis(10);
    }
    counts
}

#[test]
fn each_address_gets_only_so_many_pieces_per_second() {
    let [count] = greedy(1, PLENTY)[..] else {
        unreachable!()
    };
    // 128 at once, and then 1000 per second.
    assert!((3000..=3128).contains(&count), "{count}");
}

#[test]
fn all_together_get_only_so_many_bytes_per_second() {
    let total: usize = greedy(8, 800 * 1024).iter().sum();
    // 100 at once, and then 800 per second.
    assert!((2390..=2500).contains(&total), "{total}");
}

#[test]
fn offers_are_limited_too() {
    let mut game = Game::new(1);
    game.offer(1, PLENTY);
    let mut client = game.client(1);
    let mut offers = 0;
    for _ in 0..3 * TICKS_PER_SECOND {
        client.send(&client.ask_offer());
        client.send(&client.fetch(
            &Offer {
                sha256: [9; 32],
                ..offer(1)
            },
            0,
            1,
        ));
        game.step();
        offers += client.receive().len();
    }
    // 8 at once, and then 2 per second.
    assert!((8..=14).contains(&offers), "{offers}");
}

/// The server is called when it asks to be. Its inbox holds 1024 packets, much like a
/// real one, and what someone sends in 16 ms does not fit.
#[test]
fn someone_who_asks_as_fast_as_they_can_does_not_disturb_a_player() {
    let mut game = Game::new(2);
    let (offer, _) = game.offer(200 * PIECE_BYTES, PLENTY);
    let mut player = game.client(1);
    let ToClient::Welcome { session, .. } = player.join(&mut game) else {
        panic!("not welcome");
    };
    let mut greedy = game.client(2);
    let fetch = greedy.fetch(&offer, 0, u64::MAX).encode();
    let (start, mut next_input, mut last) = (game.now, game.now, 0);
    let (mut answered, mut longest) = (start, Duration::ZERO);
    let (mut command, mut pieces) = (0, 0);
    while game.now < start + Duration::from_secs(5) {
        let wait = game.server.update(game.now).max(Duration::from_micros(100));
        let sent = greedy.receive().len();
        assert!(sent <= 64, "{sent} in one update");
        pieces += sent;
        for message in player.receive() {
            if let ToClient::Snapshot { snapshot, .. } = message {
                (command, answered) = (snapshot.command, game.now);
            }
        }
        longest = longest.max(game.now - answered);
        let end = game.now + wait;
        while game.now < end {
            game.now += Duration::from_micros(100);
            for _ in 0..10 {
                game.network.send_from(greedy.address, game.address, &fetch);
            }
            if game.now >= next_input {
                next_input += TICK;
                last += 1;
                player.send(&ToServer::Input {
                    session,
                    seen: 0,
                    last,
                    commands: vec![Given {
                        command: Command::default(),
                        view: Moment::new(0.0),
                        actions: 0,
                    }],
                });
            }
        }
    }
    assert!((5000..=5128).contains(&pieces), "{pieces}");
    assert!(longest < Duration::from_millis(60), "{longest:?}");
    assert!(last - command < 12, "{command} of {last}");
    assert_eq!(game.server.player_count(), 1);
}
