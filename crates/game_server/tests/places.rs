// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Many players behind one address, such as in a school, through everything that limits
//! addresses: encryption and the game.

use game_server::{Config, Server};
use game_shared::protocol::*;
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use net_noise::{Guest, Host, ServerKey};
use std::cell::Cell;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::rc::Rc;
use std::time::Duration;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// As the game does while it waits.
const RESEND: Duration = Duration::from_millis(300);

/// An endpoint at the address of the school.
struct AtSchool {
    network: Network,
    endpoint: Endpoint,
}

impl Transport for AtSchool {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        let from = (Ipv4Addr::new(192, 0, 2, 1), self.endpoint.address().port());
        self.network.send_from(from.into(), to, packet);
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        self.endpoint.receive(buffer)
    }

    fn address(&self) -> io::Result<SocketAddr> {
        Ok(self.endpoint.address())
    }
}

/// Joins as the game does, and types the password when the server wants one.
struct Pupil {
    transport: Guest,
    server: SocketAddr,
    nonce: u64,
    message: ToServer,
    sent: Option<Duration>,
    is_in: bool,
    is_refused: bool,
}

impl Pupil {
    fn new(network: &Network, server: SocketAddr) -> Self {
        let transport = Box::new(AtSchool {
            network: network.clone(),
            endpoint: network.endpoint(),
        });
        let known = net_api::Server {
            must_be_known: false,
            address: server,
            name: "school",
            fingerprint: None,
            folder: None,
        };
        Self {
            transport: Guest::new(transport, known).unwrap(),
            server,
            nonce: 1,
            message: ToServer::Hello { nonce: 1 },
            sent: None,
            is_in: false,
            is_refused: false,
        }
    }

    fn update(&mut self, now: Duration) {
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = self.transport.receive(&mut buffer).unwrap() {
            match ToClient::decode(&buffer[..size]) {
                Ok(ToClient::Challenge { nonce, token }) if nonce == self.nonce => {
                    let password = if nonce == 1 { "" } else { "class" };
                    self.ask(ToServer::Join {
                        nonce,
                        token,
                        password: password.into(),
                        name: None,
                        previous: None,
                    });
                }
                Ok(ToClient::Refused { nonce, reason }) if nonce == self.nonce => {
                    if reason == Refusal::Password {
                        self.nonce += 1;
                        self.ask(ToServer::Hello { nonce: self.nonce });
                    } else {
                        assert_eq!(reason, Refusal::Full);
                        self.is_refused = true;
                    }
                }
                Ok(ToClient::Welcome { .. }) => self.is_in = true,
                _ => {}
            }
        }
        let is_due = self.sent.is_none_or(|sent| now >= sent + RESEND);
        if is_due && !self.is_in && !self.is_refused {
            self.sent = Some(now);
            let packet = self.message.encode();
            self.transport.send(self.server, &packet).unwrap();
        }
    }

    fn ask(&mut self, message: ToServer) {
        (self.message, self.sent) = (message, None);
    }
}

/// How many of these pupils are in and how many were refused after this time.
fn arrive(pupils: usize, places: Option<usize>, time: Duration) -> (usize, usize) {
    let network = Network::with_faults(Duration::from_millis(20), 0);
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let now = Rc::new(Cell::new(Duration::from_secs(100)));
    let clock = Rc::clone(&now);
    let clock = Box::new(move || clock.get());
    let host = Host::new(Box::new(endpoint), ServerKey::random().unwrap(), clock).unwrap();
    let map: Map =
        map_text::parse(b"isotope-map 1\nbox min -90 -90 -1 max 90 90 0 texture a\nspawn at 0 0 0")
            .unwrap();
    let config = Config {
        map: &map,
        map_name: "test".into(),
        map_checksum: 0,
        max_players: MAX_PLAYERS,
        entity_types: Default::default(),
    };
    let mut server = Server::new(Box::new(host), physics_classic::BACKEND, config).unwrap();
    server.set_password(Some("class")).unwrap();
    server.set_places_per_address(places);
    let mut pupils: Vec<Pupil> = (0..pupils).map(|_| Pupil::new(&network, address)).collect();
    let end = now.get() + time;
    while now.get() < end {
        now.set(now.get() + TICK);
        network.advance(TICK);
        for pupil in &mut pupils {
            pupil.update(now.get());
        }
        server.update(now.get());
    }
    let count = |is: fn(&Pupil) -> bool| pupils.iter().filter(|pupil| is(pupil)).count();
    (count(|pupil| pupil.is_in), count(|pupil| pupil.is_refused))
}

#[test]
fn a_whole_class_can_join_at_once_if_the_server_allows_it() {
    let seconds = Duration::from_secs;
    assert_eq!(arrive(21, Some(20), seconds(2)), (20, 1));
    // Their second greetings have to wait for the limit that protects forged addresses.
    let all = arrive(MAX_PLAYERS, Some(MAX_PLAYERS), seconds(5));
    assert_eq!(all, (MAX_PLAYERS, 0));
    let (joined, _) = arrive(21, None, seconds(2));
    assert!(joined <= 16, "{joined}");
}
