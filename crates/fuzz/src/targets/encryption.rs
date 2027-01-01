// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Encrypted connections, for whoever does not have the keys.

use crate::{Shape, Target};
use net_api::{MAX_DATAGRAM, MAX_PACKET, Server, Transport};
use net_memory::{Endpoint, Network};
use net_noise::{Guest, Host, Message, ServerKey};
use std::cell::RefCell;
use std::net::SocketAddr;
use std::time::Duration;

pub const NOISE: Target = Target {
    name: "encryption",
    readers: &[
        "net_noise::channel::Channel::open",
        "net_noise::guest::Guest::receive",
        "net_noise::host::Host::receive",
        "net_noise::wire::Message::decode",
    ],
    shape: Shape::Packet,
    seeds: || {
        let (id, cookie) = ([1; 8], [2; 8]);
        let noise = [9; 32];
        let data = |encrypted| Message::Data {
            counter: 3,
            encrypted,
        };
        let messages = [
            Message::Hello { id },
            Message::Cookie { id, cookie },
            Message::Start { id, cookie, noise },
            Message::Reply { id, noise: [4; 96] },
            data(&[5; 16]),
            data(&[5; MAX_PACKET + 16]),
        ];
        messages.iter().map(Message::encode).collect()
    },
    max_len: MAX_DATAGRAM + 50,
    max_memory: 1 << 20,
    max_time: Duration::from_secs(5),
    run,
};

struct Sides {
    network: Network,
    host: Host,
    host_address: SocketAddr,
    /// One that has joined, and one that waits for the server.
    guests: [(Guest, SocketAddr); 2],
    /// Where the second one sends its questions.
    listener: Endpoint,
    /// What marks the answers to those.
    id: [u8; 8],
}

impl Sides {
    fn new() -> Self {
        let network = Network::default();
        let (endpoint, mut listener) = (network.endpoint(), network.endpoint());
        let (host_address, nobody) = (endpoint.address(), listener.address());
        let key = ServerKey::random().unwrap();
        let clock = Box::new(|| Duration::from_secs(1));
        let mut host = Host::new(Box::new(endpoint), key, clock).unwrap();
        let guest = |address| {
            let endpoint = network.endpoint();
            let own = endpoint.address();
            let server = Server {
                address,
                name: "",
                fingerprint: None,
                folder: None,
                must_be_known: false,
            };
            let mut guest = Guest::new(Box::new(endpoint), server).unwrap();
            guest.send(address, b"hello").unwrap();
            (guest, own)
        };
        let (mut joined, waiting) = (guest(host_address), guest(nobody));
        while content(&mut host) != [b"hello"] {
            assert!(content(&mut joined.0).is_empty());
        }
        let question = content(&mut listener).remove(0);
        let Some(Message::Hello { id }) = Message::decode(&question) else {
            panic!("a player starts with a greeting");
        };
        Self {
            id,
            guests: [joined, waiting],
            network,
            host,
            host_address,
            listener,
        }
    }
}

/// What gets through to the game.
fn content(transport: &mut dyn Transport) -> Vec<Vec<u8>> {
    let mut buffer = [0; MAX_PACKET + 1];
    let packets = std::iter::from_fn(|| {
        let (size, _) = transport.receive(&mut buffer).unwrap()?;
        Some(buffer[..size].to_vec())
    });
    packets.filter(|packet| !packet.is_empty()).collect()
}

fn run(input: &[u8]) -> bool {
    thread_local! {
        static SIDES: RefCell<Option<Sides>> = const { RefCell::new(None) };
    }
    SIDES.with_borrow_mut(|sides| {
        let sides = sides.get_or_insert_with(Sides::new);
        let network = &sides.network;
        for (guest, address) in &mut sides.guests {
            network.send_from(*address, sides.host_address, input);
            assert!(content(&mut sides.host).is_empty(), "a forged packet");
            // Someone who reads the traffic also knows the id.
            let mut answer = input.to_vec();
            if let Some(id) = answer.get_mut(1..9) {
                id.copy_from_slice(&sides.id);
            }
            for server in [sides.host_address, sides.listener.address()] {
                network.send_from(server, *address, input);
                network.send_from(server, *address, &answer);
            }
            assert!(content(guest).is_empty(), "a forged packet");
        }
        content(&mut sides.listener);
        // The one who joined still can play.
        let (guest, address) = &mut sides.guests[0];
        guest.send(sides.host_address, b"on").unwrap();
        assert_eq!(content(&mut sides.host), [b"on"]);
        sides.host.send(*address, b"on").unwrap();
        assert_eq!(content(guest), [b"on"]);
    });
    Message::decode(input).is_some_and(|message| {
        let again = message.encode();
        assert_eq!(Message::decode(&again), Some(message));
        true
    })
}
