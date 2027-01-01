// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Downloads from a small server that does what each test says. Time is simulated.

use game_client::session::{Session, SessionError};
use game_client::transfer::Transfer;
use game_shared::protocol::*;
use net_api::limit::{Allowance, Rate};
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::net::SocketAddr;
use std::time::Duration;

const FRAME: u64 = 17;
const TICK: u64 = 16;
/// Tokens of the last and of this period are good.
const TOKEN_MILLIS: u64 = 10_000;

fn file(size: usize) -> Vec<u8> {
    (0..size).map(|i| (i ^ i >> 8 ^ i >> 16) as u8).collect()
}

fn offer(size: usize) -> Offer {
    Offer {
        sha256: [7; 32],
        size: size as u64,
        name: "Race".into(),
        version: "1.0".into(),
        author: "Ada".into(),
        license: "MIT".into(),
    }
}

struct Server {
    endpoint: Endpoint,
    offer: Option<Offer>,
    file: Vec<u8>,
    rate: Rate,
    left: Allowance,
    is_silent: bool,
    is_hostile: bool,
    /// Requests with an old token.
    expired: u32,
    fetches: u32,
    sent: u32,
    most_at_once: u32,
}

impl Server {
    fn new(network: &Network, size: usize) -> Self {
        let rate = Rate {
            burst: 128.0,
            per_second: 1000.0,
        };
        Self {
            endpoint: network.endpoint(),
            offer: Some(offer(size)),
            file: file(size),
            rate,
            left: Allowance::new(rate, Duration::ZERO),
            is_silent: false,
            is_hostile: false,
            expired: 0,
            fetches: 0,
            sent: 0,
            most_at_once: 0,
        }
    }

    fn is_good(&mut self, token: u64, millis: u64) -> bool {
        let is_good = token + 1 >= millis / TOKEN_MILLIS;
        self.expired += u32::from(!is_good);
        is_good
    }

    fn update(&mut self, millis: u64) {
        let mut buffer = [0; MAX_PACKET + 1];
        let before = self.sent;
        while let Some((size, from)) = self.endpoint.receive(&mut buffer).unwrap() {
            if self.is_silent {
                continue;
            }
            match ToServer::decode(&buffer[..size]).unwrap() {
                ToServer::Hello { nonce } => {
                    let token = millis / TOKEN_MILLIS;
                    self.send(from, &ToClient::Challenge { nonce, token });
                }
                ToServer::AskOffer { nonce, token } if self.is_good(token, millis) => {
                    let offer = self.offer.clone();
                    self.send(from, &ToClient::Offer { nonce, offer });
                }
                ToServer::Fetch {
                    nonce,
                    token,
                    id,
                    first,
                    wanted,
                } if self.is_good(token, millis) => {
                    self.fetches += 1;
                    let offer = self.offer.clone();
                    if offer.as_ref().is_none_or(|offer| offer.id() != id) {
                        self.send(from, &ToClient::Offer { nonce, offer });
                        continue;
                    }
                    for bit in (0..64).filter(|bit| wanted >> bit & 1 == 1) {
                        if self.left.take(self.rate, Duration::from_millis(millis)) {
                            self.send_piece(from, nonce, id, first + bit);
                        }
                    }
                }
                _ => {}
            }
        }
        self.most_at_once = self.most_at_once.max(self.sent - before);
    }

    fn send(&mut self, to: SocketAddr, message: &ToClient) {
        self.endpoint.send(to, &message.encode()).unwrap();
    }

    fn send_piece(&mut self, to: SocketAddr, nonce: u64, id: u64, index: u32) {
        let start = index as usize * PIECE_BYTES;
        let end = self.file.len().min(start + PIECE_BYTES);
        let good = ToClient::Piece {
            nonce,
            id,
            index,
            bytes: self.file[start..end].to_vec(),
        };
        self.sent += 1;
        if self.is_hostile {
            let bad = |nonce, id, index, length| ToClient::Piece {
                nonce,
                id,
                index,
                bytes: vec![0xba; length],
            };
            let last = offer(self.file.len()).pieces() - 1;
            let wrong_length = if index == last { PIECE_BYTES } else { 1000 };
            for piece in [
                bad(nonce + 1, id, index, end - start),
                bad(nonce, id + 1, index, end - start),
                bad(nonce, id, index, wrong_length),
                bad(nonce, id, last + 1, PIECE_BYTES),
                bad(nonce, id, u32::MAX, PIECE_BYTES),
            ] {
                self.send(to, &piece);
            }
            // Before anything asks for it.
            if index + 1000 < last {
                self.send(to, &bad(nonce, id, index + 1000, PIECE_BYTES));
            }
            self.send(to, &good);
        }
        self.send(to, &good);
    }
}

struct Run {
    network: Network,
    server: Server,
    transfer: Transfer,
    millis: u64,
    taken: Vec<u8>,
}

impl Run {
    /// Downloads a file of this size from a place in it on. `trip` is there and back.
    fn fetch(size: usize, from: usize, trip: u64, loss_percent: u64) -> Self {
        let network = Network::with_faults(Duration::from_millis(trip / 2), loss_percent);
        let server = Server::new(&network, size);
        let client = Box::new(network.endpoint());
        let address = server.endpoint.address();
        let transfer = Transfer::fetch(client, address, offer(size), from as u64).unwrap();
        Self::new(network, server, transfer)
    }

    fn ask(offer: Option<Offer>, loss_percent: u64) -> Self {
        let network = Network::with_faults(Duration::from_millis(25), loss_percent);
        let mut server = Server::new(&network, 0);
        server.offer = offer;
        let client = Box::new(network.endpoint());
        let transfer = Transfer::ask(client, server.endpoint.address()).unwrap();
        Self::new(network, server, transfer)
    }

    fn new(network: Network, server: Server, transfer: Transfer) -> Self {
        Self {
            network,
            server,
            transfer,
            millis: 0,
            taken: Vec::new(),
        }
    }

    /// Until it is done or this much time has passed.
    fn go(&mut self, seconds: u64) -> Result<(), SessionError> {
        let end = self.millis + seconds * 1000;
        while self.millis < end && !self.transfer.is_done() {
            if self.millis.is_multiple_of(TICK) {
                self.server.update(self.millis);
            }
            if self.millis.is_multiple_of(FRAME) {
                self.transfer.update(Duration::from_millis(self.millis))?;
                self.taken.extend(self.transfer.take());
            }
            self.network.advance(Duration::from_millis(1));
            self.millis += 1;
        }
        Ok(())
    }

    /// Goes to the end. Returns the bytes per second.
    fn finish(&mut self) -> f32 {
        self.go(120).unwrap();
        let progress = self.transfer.progress();
        assert!(self.transfer.is_done(), "{progress}");
        assert_eq!(progress, self.server.file.len() as u64);
        self.taken.len() as f32 / (self.millis as f32 / 1000.0)
    }
}

#[test]
fn a_server_says_what_it_offers() {
    for offered in [Some(offer(5000)), None] {
        for loss in [0, 30] {
            let mut run = Run::ask(offered.clone(), loss);
            assert_eq!(run.transfer.offer(), None);
            run.go(10).unwrap();
            assert_eq!(run.transfer.offer(), Some(&offered));
            assert!(run.transfer.take().is_empty());
        }
    }
}

#[test]
fn a_file_arrives_whole_and_fast() {
    let mut run = Run::fetch(5_000_000, 0, 50, 0);
    let speed = run.finish();
    assert!(run.taken == run.server.file);
    assert!(speed > 850_000.0, "{speed}");
    // Nothing had to come twice, and few packets asked for it.
    let pieces = offer(5_000_000).pieces();
    assert_eq!(run.server.sent, pieces);
    assert!(run.server.fetches < pieces / 10, "{}", run.server.fetches);
    assert!(run.server.most_at_once <= 60, "{}", run.server.most_at_once);
}

#[test]
fn a_download_goes_on_from_any_byte() {
    for size in [1, 1024, 1025, 9000] {
        for from in [0, 1, 1023, 1024, 1025, 5000, 8999, 9000] {
            if from > size {
                continue;
            }
            let mut run = Run::fetch(size, from, 50, 0);
            assert_eq!(run.transfer.progress(), from as u64);
            run.finish();
            assert!(run.taken == run.server.file[from..], "{size} {from}");
        }
    }
}

#[test]
fn a_bad_connection_only_makes_it_slower() {
    // With 50 ms each way.
    let mut run = Run::fetch(1_000_000, 0, 100, 10);
    let speed = run.finish();
    assert!(run.taken == run.server.file);
    assert!(speed > 60_000.0, "{speed}");
    let needed = offer(1_000_000).pieces();
    assert!(run.server.sent < needed * 3 / 2, "{}", run.server.sent);
}

#[test]
fn a_very_long_way_is_no_loss() {
    let mut run = Run::fetch(1_000_000, 0, 1500, 0);
    run.finish();
    assert!(run.taken == run.server.file);
    let needed = offer(1_000_000).pieces();
    assert!(run.server.sent < needed * 5 / 4, "{}", run.server.sent);
}

#[test]
fn tokens_are_renewed_before_they_expire() {
    let mut run = Run::fetch(3_000_000, 0, 50, 0);
    // So that it takes 30 seconds.
    run.server.rate = Rate {
        burst: 16.0,
        per_second: 100.0,
    };
    let speed = run.finish();
    assert!(run.taken == run.server.file);
    assert!(speed > 80_000.0, "it uses what it gets: {speed}");
    assert_eq!(run.server.expired, 0);
}

#[test]
fn a_silent_server_ends_it_and_a_short_silence_does_not() {
    let mut run = Run::fetch(5_000_000, 0, 50, 0);
    run.server.is_silent = true;
    assert!(matches!(run.go(9), Ok(())));
    assert!(matches!(run.go(2), Err(SessionError::NoAnswer)));

    let mut run = Run::fetch(20_000_000, 0, 50, 0);
    for _ in 0..2 {
        run.go(3).unwrap();
        run.server.is_silent = true;
        run.go(8).unwrap();
        run.server.is_silent = false;
    }
    run.go(3).unwrap();
    run.server.is_silent = true;
    assert!(matches!(run.go(11), Err(SessionError::Lost)));
}

#[test]
fn a_server_that_only_greets_ends_it() {
    let mut run = Run::fetch(5000, 0, 50, 0);
    run.server.rate.burst = 0.0;
    assert!(matches!(run.go(12), Err(SessionError::NoAnswer)));
}

#[test]
fn a_program_that_was_paused_goes_on() {
    let mut run = Run::fetch(3_000_000, 0, 50, 0);
    run.go(1).unwrap();
    run.network.advance(Duration::from_secs(60));
    run.millis += 60_000;
    run.finish();
    assert!(run.taken == run.server.file);
}

#[test]
fn pieces_that_nobody_asked_for_are_ignored() {
    for loss in [0, 10] {
        let mut run = Run::fetch(1_500_500, 777, 50, loss);
        run.server.is_hostile = true;
        run.finish();
        assert!(run.taken == run.server.file[777..]);
    }
}

#[test]
fn what_nobody_takes_does_not_fill_the_memory() {
    let mut run = Run::fetch(5_000_000, 0, 50, 0);
    for _ in 0..500 {
        run.server.update(run.millis);
        run.transfer
            .update(Duration::from_millis(run.millis))
            .unwrap();
        run.network.advance(Duration::from_millis(16));
        run.millis += 16;
    }
    assert_eq!(run.transfer.progress(), 512 * PIECE_BYTES as u64);
}

#[test]
fn another_offer_ends_it() {
    let other = Offer {
        sha256: [8; 32],
        ..offer(5_000_000)
    };
    for offered in [Some(other), None] {
        let mut run = Run::fetch(5_000_000, 0, 50, 0);
        run.go(1).unwrap();
        run.server.offer = offered;
        let error = run.go(1).unwrap_err();
        assert!(matches!(error, SessionError::OtherOffer), "{error}");
        assert_eq!(error.to_string(), "the server now offers another game");
    }
}

/// So that the place is free at once, for example after a download.
#[test]
fn whoever_does_not_have_the_map_gives_the_place_back() {
    for has_other in [false, true] {
        let network = Network::default();
        let mut server = network.endpoint();
        let load: game_client::LoadMap = match has_other {
            true => Box::new(|_| Ok((map_text::parse(b"isotope-map 1\nspawn at 0 0 0")?, 1))),
            false => Box::new(|_| Err("no such map".into())),
        };
        let client = Box::new(network.endpoint());
        let physics = physics_classic::BACKEND;
        let mut session = Session::new(client, server.address(), physics, load).unwrap();
        let mut byes = 0;
        let mut error = None;
        for i in 0..10 {
            let now = Duration::from_millis(i * FRAME);
            error = error.or(session.update(now, Command::default()).err());
            let mut buffer = [0; MAX_PACKET + 1];
            while let Some((size, from)) = server.receive(&mut buffer).unwrap() {
                let answer = match ToServer::decode(&buffer[..size]).unwrap() {
                    ToServer::Hello { nonce } => ToClient::Challenge { nonce, token: 1 },
                    ToServer::Join { nonce, .. } => ToClient::Welcome {
                        nonce,
                        session: 5,
                        server: "Friday".into(),
                        map: "room".into(),
                        checksum: 2,
                        allows_cheats: false,
                        yaw: 0.0,
                        pitch: 0.0,
                        actions: Vec::new(),
                        goes_on: false,
                    },
                    ToServer::Bye { session: 5 } => {
                        byes += 1;
                        continue;
                    }
                    other => panic!("{other:?}"),
                };
                server.send(from, &answer.encode()).unwrap();
            }
            if error.is_some() {
                break;
            }
        }
        match error {
            Some(SessionError::OtherMap(_)) if has_other => {}
            Some(SessionError::Map(_)) if !has_other => {}
            other => panic!("{other:?}"),
        }
        assert_eq!(byes, 3);
    }
}
