// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A player measures how good the connection is, and tells the server. The server here
//! loses some packets on purpose and disagrees about where the player is.

use game_client::session::Session;
use game_shared::health::{ADDED, Kind};
use game_shared::protocol::*;
use glam::Vec3;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Command, PlayerState};
use std::net::SocketAddr;
use std::time::Duration;
use world::{Columns, PlayerName};

const ROOM: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -50 -50 -1 max 50 50 0 texture a";
const SESSION: u64 = 5;
const TICKS: u32 = 60 * 8;

/// Counts what it sends, also what gets lost.
struct Server {
    endpoint: Endpoint,
    player: Option<SocketAddr>,
    sent: u32,
    bytes: usize,
    /// The packets of the player, and the last one's report.
    arrived: u32,
    report: Option<ToServer>,
    last_command: u32,
}

impl Server {
    fn send(&mut self, message: &ToClient, is_lost: bool) {
        self.sent += 1;
        if let Some(player) = self.player
            && !is_lost
        {
            let packet = message.encode();
            self.bytes += packet.len() + ADDED;
            self.endpoint.send(player, &packet).unwrap();
        }
    }

    fn receive(&mut self) {
        let mut buffer = [0; MAX_PACKET + 1];
        while let Some((size, from)) = self.endpoint.receive(&mut buffer).unwrap() {
            self.player = Some(from);
            let message = ToServer::decode(&buffer[..size]).unwrap();
            self.arrived += u32::from(!matches!(
                message,
                ToServer::Hello { .. } | ToServer::Join { .. }
            ));
            match message {
                ToServer::Hello { nonce } => {
                    let packet = ToClient::Challenge { nonce, token: 1 }.encode();
                    self.endpoint.send(from, &packet).unwrap();
                }
                ToServer::Join { nonce, .. } => {
                    let welcome = ToClient::Welcome {
                        nonce,
                        session: SESSION,
                        server: String::new(),
                        map: "room".into(),
                        checksum: 1,
                        yaw: 0.0,
                        pitch: 0.0,
                        allows_cheats: true,
                        actions: Vec::new(),
                        goes_on: false,
                    };
                    self.send(&welcome, false);
                    let row = Row {
                        number: 4,
                        name: PlayerName::new("Anna").unwrap(),
                        is_you: true,
                        is_muted: false,
                        columns: Columns::new(),
                    };
                    let rows = ToClient::Rows {
                        session: SESSION,
                        after: 0,
                        upto: 1,
                        rows: vec![(0, Some(row))],
                    };
                    self.send(&rows, false);
                }
                ToServer::Input { last, .. } => self.last_command = last,
                ToServer::Report { sent, .. } => {
                    assert_eq!(sent, self.arrived, "every packet counts");
                    self.report = Some(message);
                }
                _ => {}
            }
        }
    }

    fn snapshot(&mut self, tick: u32, (place, jumps): (Vec3, u8), is_lost: bool) {
        let snapshot = Snapshot {
            jumps,
            turned: 0.0,
            tick,
            base: None,
            command: self.last_command,
            you: PlayerState {
                on_ground: true,
                ..PlayerState::at(place)
            },
            fallen: false,
            is_alone: true,
            others: Vec::new(),
            motions: Vec::new(),
            shared: Vec::new(),
            presses: Vec::new(),
            usable: None,
            carried: Vec::new(),
            doing: None,
            item: None,
            control: None,
            tilt: None,
        };
        let session = SESSION;
        self.send(&ToClient::Snapshot { session, snapshot }, is_lost);
    }
}

/// Plays for a while. Every tenth snapshot gets lost, and `place` says where the server has
/// the player at a tick, and how often it put them somewhere at once.
fn play(
    place: impl Fn(u32) -> (Vec3, u8),
    mut each: impl FnMut(u32, &mut Session),
) -> (Session, Server) {
    let network = Network::default();
    let mut server = Server {
        endpoint: network.endpoint(),
        player: None,
        sent: 0,
        bytes: 0,
        arrived: 0,
        report: None,
        last_command: 0,
    };
    let load = |_: &str| Ok((map_text::parse(ROOM).unwrap(), 1));
    let mut session = Session::new(
        Box::new(network.endpoint()),
        server.endpoint.address(),
        physics_classic::BACKEND,
        Box::new(load),
    )
    .unwrap();
    assert_eq!(session.health(), None);
    for tick in 1..=TICKS {
        server.receive();
        if server.last_command > 0 || session.map().is_some() {
            server.snapshot(tick, place(tick), tick % 10 == 0);
            if tick % 60 == 0 {
                let delays = ToClient::Delays {
                    session: SESSION,
                    tick,
                    delays: vec![(0, 120), (3, 999)],
                    sent: server.sent + 1,
                    lost: Some(7),
                };
                server.send(&delays, false);
            }
        }
        each(tick, &mut session);
        let now = Duration::from_secs(1) * tick / 60;
        session.update(now, Command::default()).unwrap();
    }
    server.receive();
    (session, server)
}

#[test]
fn a_player_and_the_server_learn_how_good_the_connection_is() {
    // Half a metre to the side, once in a second.
    let place = |tick: u32| (Vec3::X * 0.5 * (tick / 60) as f32, 0);
    let (session, server) = play(place, |_, _| {});
    let health = session.health().unwrap();
    assert_eq!(health.delay, Some(Duration::from_secs_f32(0.12)));
    let lost = health.lost_to_player.unwrap();
    assert!((0.08..0.11).contains(&lost), "{lost}");
    assert_eq!(health.lost_from_player, Some(0.07));
    let average = server.bytes as f32 / (TICKS / 60) as f32;
    assert!((health.to_player / average - 1.0).abs() < 0.1, "{health:?}");
    assert!(health.from_player > 1000.0);
    assert_eq!(health.kinds[0].0, Kind::You);
    assert!((0.8..=1.2).contains(&health.corrections), "{health:?}");
    assert!((health.farthest - 0.5).abs() < 0.01, "{health:?}");

    let Some(ToServer::Report {
        lost,
        corrections,
        farthest,
        ..
    }) = server.report
    else {
        panic!("no report arrived");
    };
    assert!((8..=11).contains(&lost.unwrap()), "{lost:?}");
    assert!((4..=6).contains(&corrections), "{corrections}");
    assert!((farthest - 0.5).abs() < 0.01, "{farthest}");
}

#[test]
fn a_cheat_that_moves_the_player_is_no_correction() {
    let far = Vec3::new(20.0, 0.0, 0.0);
    let went = TICKS - 100;
    let place = |tick| {
        if tick < went {
            (Vec3::ZERO, 0)
        } else {
            (far, 1)
        }
    };
    let (session, _) = play(place, |tick, session| {
        if tick == went {
            session.cheat(Cheat::GoTo(far)).unwrap();
        }
    });
    assert!(session.player().unwrap().position.distance(far) < 0.1);
    assert_eq!(session.health().unwrap().corrections, 0.0);
}
