// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a server says of itself to whoever asks.

use game_server::{Config, Server};
use game_shared::about::About;
use game_shared::protocol::{ToClient, ToServer, VERSION};
use map_api::Map;
use net_api::ask::{question, read_answer};
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use net_noise::{Guest, Host, ServerKey};
use std::cell::Cell;
use std::net::{Ipv4Addr, SocketAddr};
use std::rc::Rc;
use std::time::Duration;

const SERVER: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 1);

struct Game {
    network: Network,
    server: Server,
    now: Rc<Cell<Duration>>,
    /// Someone who looks for a server.
    stranger: Endpoint,
}

fn map() -> Map {
    let text = "isotope-map 1\nbox min -9 -9 -1 max 9 9 0 texture a\nspawn at 0 0 0";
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
        let now = Rc::new(Cell::new(Duration::ZERO));
        let (key, clock) = (ServerKey::random().unwrap(), now.clone());
        let host = Host::new(
            Box::new(network.endpoint()),
            key,
            Box::new(move || clock.get()),
        );
        let transport = Box::new(host.unwrap());
        let map = map();
        let config = config(&map, "first");
        Self {
            server: Server::new(transport, physics_classic::BACKEND, config).unwrap(),
            stranger: network.endpoint(),
            network,
            now,
        }
    }

    fn step(&mut self) {
        self.now.set(self.now.get() + Duration::from_millis(20));
        self.server.update(self.now.get());
    }

    fn ask(&mut self) -> Option<About> {
        self.stranger.send(SERVER, &question(7)).unwrap();
        self.step();
        let mut buffer = [0; MAX_PACKET];
        let (size, from) = self.stranger.receive(&mut buffer).unwrap()?;
        assert_eq!(from, SERVER);
        let (number, about) = read_answer(&buffer[..size]).unwrap();
        assert_eq!(number, 7);
        Some(About::decode(about).unwrap())
    }

    /// Returns the player, who would leave otherwise.
    fn join(&mut self) -> Guest {
        let server = net_api::Server {
            address: SERVER,
            name: "",
            fingerprint: None,
            folder: None,
            must_be_known: false,
        };
        let mut guest = Guest::new(Box::new(self.network.endpoint()), server).unwrap();
        let mut message = ToServer::Hello { nonce: 1 };
        for _ in 0..10 {
            guest.send(SERVER, &message.encode()).unwrap();
            self.step();
            let mut buffer = [0; MAX_PACKET];
            while let Some((size, _)) = guest.receive(&mut buffer).unwrap() {
                match ToClient::decode(&buffer[..size]) {
                    Ok(ToClient::Challenge { nonce, token }) => {
                        message = ToServer::Join {
                            nonce,
                            token,
                            password: String::new(),
                            name: None,
                            previous: None,
                        };
                    }
                    Ok(ToClient::Welcome { .. }) => return guest,
                    _ => {}
                }
            }
        }
        panic!("nobody joined");
    }
}

#[test]
fn whoever_asks_learns_how_the_server_is_now() {
    let mut game = Game::new();
    assert_eq!(game.ask(), None);
    game.server.introduce(Some("Hill race".into()));
    let mut expected = About {
        version: VERSION,
        game: "Hill race".into(),
        name: String::new(),
        map: "first".into(),
        players: 0,
        places: 8,
        has_password: false,
    };
    assert_eq!(game.ask().as_ref(), Some(&expected));
    let _player = game.join();
    expected.players = 1;
    assert_eq!(game.ask().as_ref(), Some(&expected));
    game.server.set_name("Friday".into()).unwrap();
    game.server.set_password(Some("secret")).unwrap();
    (expected.name, expected.has_password) = ("Friday".into(), true);
    assert_eq!(game.ask().as_ref(), Some(&expected));
    let map = map();
    let next = config(&map, "second");
    game.server
        .change_map(physics_classic::BACKEND, next)
        .unwrap();
    // Players have to join again.
    (expected.map, expected.players) = ("second".into(), 0);
    assert_eq!(game.ask().as_ref(), Some(&expected));
    game.server.introduce(None);
    assert_eq!(game.ask(), None);
}

/// Counts what it is told.
struct Counter(Rc<Cell<usize>>);

impl Transport for Counter {
    fn send(&mut self, _: SocketAddr, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }

    fn receive(&mut self, _: &mut [u8]) -> std::io::Result<Option<(usize, SocketAddr)>> {
        Ok(None)
    }

    fn address(&self) -> std::io::Result<SocketAddr> {
        Ok(SERVER)
    }

    fn tell_about(&mut self, _: &[u8]) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn the_transport_is_told_only_what_is_new() {
    let (told, map) = (Rc::new(Cell::new(0)), map());
    let transport = Box::new(Counter(told.clone()));
    let config = config(&map, "first");
    let mut server = Server::new(transport, physics_classic::BACKEND, config).unwrap();
    let mut told_after = |change: fn(&mut Server)| {
        change(&mut server);
        for i in 0..5 {
            server.update(Duration::from_millis(20 * i));
        }
        told.replace(0)
    };
    assert_eq!(told_after(|_| {}), 0);
    assert_eq!(told_after(|s| s.introduce(Some("Hill race".into()))), 1);
    assert_eq!(told_after(|_| {}), 0);
    assert_eq!(told_after(|s| s.set_name("Friday".into()).unwrap()), 1);
    assert_eq!(told_after(|s| s.introduce(None)), 1);
}
