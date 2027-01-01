// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that whoever runs the server sends from elsewhere.

use game_server::{Config, Order, Server};
use game_shared::protocol::*;
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use std::net::SocketAddr;
use std::time::Duration;

const PASSWORD: &str = "open sesame";

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
}

impl Game {
    fn new() -> Self {
        let map: Map =
            map_text::parse(b"isotope-map 1\nbox min -9 -9 -1 max 9 9 0 texture a\nspawn at 0 0 0")
                .unwrap();
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players: 1,
            entity_types: Default::default(),
        };
        let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        server.set_administration_password(Some(PASSWORD));
        Self {
            network,
            server,
            address,
            now: Duration::ZERO,
        }
    }

    /// Lets time pass and returns the new orders.
    fn wait(&mut self, millis: u64) -> Vec<Order> {
        self.now += Duration::from_millis(millis);
        self.server.update(self.now);
        self.server.take_orders()
    }

    fn administrator(&mut self) -> Administrator {
        let mut administrator = Administrator {
            endpoint: self.network.endpoint(),
            server: self.address,
            token: 0,
        };
        administrator.greet(self);
        administrator
    }
}

struct Administrator {
    endpoint: Endpoint,
    server: SocketAddr,
    token: u64,
}

impl Administrator {
    fn greet(&mut self, game: &mut Game) {
        let hello = ToServer::Hello { nonce: 1 };
        self.endpoint.send(self.server, &hello.encode()).unwrap();
        game.wait(0);
        let [ToClient::Challenge { token, .. }] = self.receive()[..] else {
            panic!("no token");
        };
        self.token = token;
    }

    fn send(&mut self, number: u32, password: &str, order: &str) {
        let message = ToServer::Administer {
            nonce: 1,
            token: self.token,
            number,
            password: password.into(),
            order: order.into(),
        };
        self.endpoint.send(self.server, &message.encode()).unwrap();
    }

    /// Sends this order, which the server must take and answer.
    fn give(&mut self, game: &mut Game, number: u32, order: &str, answer: &str) {
        self.send(number, PASSWORD, order);
        let [order] = &game.wait(0)[..] else {
            panic!("no order {number}");
        };
        game.server.answer_order(order.id, answer);
    }

    fn receive(&mut self) -> Vec<ToClient> {
        let mut buffer = [0; MAX_PACKET + 1];
        let mut messages = Vec::new();
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            messages.push(ToClient::decode(&buffer[..size]).unwrap());
        }
        messages
    }

    /// The numbers and texts of the parts that have arrived.
    fn parts(&mut self) -> Vec<(u32, String)> {
        let messages = self.receive().into_iter().zip(0..);
        let parts = messages.map(|(message, index)| match message {
            ToClient::Administered {
                number,
                answer: Administered::Part { part, text, .. },
                ..
            } => {
                assert_eq!(part, index);
                (number, text)
            }
            other => panic!("{other:?}"),
        });
        parts.collect()
    }

    fn refusals(&mut self) -> Vec<NoAdministration> {
        let messages = self.receive().into_iter();
        let refusals = messages.map(|message| match message {
            ToClient::Administered {
                answer: Administered::Refused(why),
                ..
            } => why,
            other => panic!("{other:?}"),
        });
        refusals.collect()
    }
}

#[test]
fn an_order_runs_once_however_often_it_arrives() {
    let mut game = Game::new();
    let mut someone = game.administrator();
    someone.send(1, PASSWORD, "status");
    someone.send(1, PASSWORD, "status");
    let orders = game.wait(0);
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].text, "status");
    // While the program is busy, there is nothing to say.
    someone.send(1, PASSWORD, "status");
    assert_eq!(game.wait(300), []);
    assert_eq!(someone.receive(), []);

    game.server.answer_order(orders[0].id, "fine");
    let answer = [(1, "fine".to_string())];
    assert_eq!(someone.parts(), answer);
    for _ in 0..3 {
        // Two that arrive together are about the same lost packet.
        someone.send(1, PASSWORD, "status");
        someone.send(1, PASSWORD, "status");
        assert_eq!(game.wait(300), []);
        assert_eq!(someone.parts(), answer);
    }
    game.server.answer_order(orders[0].id, "another answer");
    assert_eq!(someone.receive(), []);
}

#[test]
fn late_and_hasty_orders_change_nothing() {
    let mut game = Game::new();
    let mut someone = game.administrator();
    someone.give(&mut game, 1, "first", "1");
    someone.send(2, PASSWORD, "second");
    let second = game.wait(0);
    someone.receive();
    someone.send(1, PASSWORD, "first");
    someone.send(3, PASSWORD, "third");
    assert_eq!(game.wait(300), [], "the second one has no answer yet");
    game.server.answer_order(second[0].id, "2");
    assert_eq!(someone.parts(), [(2, "2".into())]);
    someone.give(&mut game, 3, "third", "3");
    assert_eq!(someone.parts(), [(3, "3".into())]);
    someone.send(0, PASSWORD, "no number");
    assert_eq!(game.wait(300), []);
}

#[test]
fn orders_need_the_password() {
    let mut game = Game::new();
    let mut someone = game.administrator();
    for guess in ["open", "says", "me", "now", "please"] {
        someone.send(1, guess, "stop");
    }
    assert_eq!(game.wait(0), []);
    assert_eq!(someone.refusals(), [NoAdministration::WrongPassword; 5]);
    someone.send(1, PASSWORD, "stop");
    assert_eq!(game.wait(0), []);
    assert_eq!(someone.refusals(), [NoAdministration::Wait]);
    // A flood gets few answers.
    for _ in 0..1000 {
        someone.send(1, "guess", "stop");
    }
    assert_eq!(game.wait(0), []);
    assert!(someone.refusals().len() < 32);

    game.now += Duration::from_secs(60);
    someone.greet(&mut game);
    someone.give(&mut game, 1, "stop", "stopping");
    assert_eq!(someone.parts().len(), 1);
}

#[test]
fn a_server_without_a_password_takes_no_orders() {
    let mut game = Game::new();
    let mut someone = game.administrator();
    for password in [None, Some("")] {
        game.server.set_administration_password(password);
        someone.send(1, "", "stop");
        assert_eq!(game.wait(0), []);
        assert_eq!(someone.refusals(), [NoAdministration::Off]);
    }
}

#[test]
fn orders_need_a_fresh_token() {
    let mut game = Game::new();
    let mut someone = game.administrator();
    game.now += Duration::from_secs(20);
    someone.send(1, PASSWORD, "stop");
    assert_eq!(game.wait(0), []);
    assert_eq!(someone.receive(), []);
}

#[test]
fn long_answers_come_in_parts_and_are_cut_between_characters() {
    let mut game = Game::new();
    let mut someone = game.administrator();
    let long = "a€🦀".repeat(3000);
    someone.give(&mut game, 1, "long", &long);
    let whole: String = someone.parts().into_iter().map(|(_, text)| text).collect();
    assert_eq!(whole, long);

    // So that every end of a part falls into the middle of a character.
    let too_long = format!("a{}", "🦀".repeat(10_000));
    someone.give(&mut game, 2, "too long", &too_long);
    let parts = someone.parts();
    assert_eq!(parts.len(), MAX_ANSWER_PARTS);
    let whole: String = parts.into_iter().map(|(_, text)| text).collect();
    let (start, notice) = whole.split_once('\n').unwrap();
    assert!(too_long.starts_with(start));
    assert!(notice.contains("too long"), "{notice}");

    someone.give(&mut game, 3, "nothing", "");
    assert_eq!(someone.parts(), [(3, String::new())]);
}

#[test]
fn many_administrators_take_the_places_of_silent_ones_but_not_of_waiting_ones() {
    const MANY: usize = 100;
    let mut game = Game::new();
    let mut first = game.administrator();
    first.send(1, PASSWORD, "first");
    let waiting = game.wait(0);
    for _ in 0..MANY {
        game.wait(200);
        game.administrator().give(&mut game, 1, "another", "done");
    }
    game.server.answer_order(waiting[0].id, "after all");
    assert_eq!(first.parts(), [(1, "after all".into())]);

    // Nobody answers these, so they fill all places.
    let orders = (0..MANY).map(|_| {
        game.wait(200);
        game.administrator().send(1, PASSWORD, "unanswered");
        game.wait(0).len()
    });
    let taken: usize = orders.sum();
    assert!(taken < 20, "{taken}");
}
