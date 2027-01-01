// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A player asks a server for the shapes of debugging views.

use debug_shapes::Shape;
use game_client::session::Session;
use game_shared::protocol::*;
use glam::Vec3;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::net::SocketAddr;
use std::time::Duration;

const ROOM: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -50 -50 -1 max 50 50 0 texture a";
const SESSION: u64 = 5;

struct Game {
    server: Endpoint,
    session: Session,
    allows_cheats: bool,
    client: Option<SocketAddr>,
    frames: u32,
}

impl Game {
    fn new(allows_cheats: bool) -> Self {
        let network = Network::default();
        let server = network.endpoint();
        let load = |_: &str| Ok((map_text::parse(ROOM).unwrap(), 1));
        let session = Session::new(
            Box::new(network.endpoint()),
            server.address(),
            physics_classic::BACKEND,
            Box::new(load),
        );
        let mut game = Self {
            server,
            session: session.unwrap(),
            allows_cheats,
            client: None,
            frames: 0,
        };
        game.run(5);
        assert!(game.session.map().is_some());
        game
    }

    /// Returns what the player asked for in these frames, each with its views.
    fn run(&mut self, frames: u32) -> Vec<String> {
        let mut asked = Vec::new();
        for _ in 0..frames {
            self.frames += 1;
            let now = Duration::from_millis(20) * self.frames;
            self.session.update(now, Command::default()).unwrap();
            let mut buffer = [0; MAX_PACKET + 1];
            while let Some((size, from)) = self.server.receive(&mut buffer).unwrap() {
                let answer = match ToServer::decode(&buffer[..size]).unwrap() {
                    ToServer::Hello { nonce } => ToClient::Challenge { nonce, token: 1 },
                    ToServer::Join { nonce, .. } => ToClient::Welcome {
                        nonce,
                        session: SESSION,
                        server: "Friday".into(),
                        map: "room".into(),
                        checksum: 1,
                        yaw: 0.0,
                        pitch: 0.0,
                        allows_cheats: self.allows_cheats,
                        actions: Vec::new(),
                        goes_on: false,
                    },
                    ToServer::Show { session, views } => {
                        assert_eq!(session, SESSION);
                        asked.push(views.join(" "));
                        continue;
                    }
                    _ => continue,
                };
                self.client = Some(from);
                self.server.send(from, &answer.encode()).unwrap();
            }
        }
        asked
    }

    fn send(&mut self, session: u64, tick: u32, shapes: &[Shape]) {
        for part in shape_parts(session, tick, shapes) {
            let client = self.client.unwrap();
            self.server.send(client, &part.encode()).unwrap();
        }
        self.run(1);
    }

    fn show(&mut self, views: &[&str]) {
        self.session
            .show_shapes(views.iter().map(|view| (*view).into()));
    }

    fn count(&self) -> usize {
        self.session.shapes().count()
    }
}

/// So many that they need several packets.
fn many() -> Vec<Shape> {
    let sphere = |x| Shape::sphere(Vec3::X * x as f32, 1.0);
    (0..300).map(sphere).collect()
}

#[test]
fn a_player_sees_what_they_asked_for() {
    let mut game = Game::new(true);
    assert_eq!(game.run(60), [""; 0]);
    game.send(SESSION, 1, &many());
    assert!(!game.session.has_shapes(), "nobody asked for it");

    game.show(&["triggers", "aim"]);
    assert_eq!(game.run(1), ["aim triggers"]);
    assert_eq!(game.run(100), ["aim triggers"; 2]);
    game.send(SESSION, 7, &many());
    assert_eq!(game.count(), 300);
    game.send(SESSION, 1, &many()[..1]);
    game.send(SESSION + 1, 13, &many()[..1]);
    assert_eq!(game.count(), 300, "older, and of another game");
    game.send(SESSION, 13, &[]);
    assert!(game.session.has_shapes() && game.count() == 0);
    game.send(SESSION, 19, &many());
    game.run(60);
    assert!(!game.session.has_shapes(), "the server went silent");

    game.send(SESSION, 25, &many());
    game.show(&[]);
    assert_eq!(game.count(), 0);
    assert_eq!(game.run(200), [""]);
}

#[test]
fn a_server_without_cheats_hears_nothing_and_shows_nothing() {
    let mut game = Game::new(false);
    game.show(&["triggers"]);
    assert_eq!(game.run(100), [""; 0]);
    game.send(SESSION, 7, &many());
    assert!(!game.session.has_shapes());
}
