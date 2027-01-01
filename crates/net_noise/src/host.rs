// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The server's side.

use crate::channel::Channel;
use crate::keys::ServerKey;
use crate::wire::{Message, REPLY_NOISE, START_NOISE};
use crate::{noise, prologue, random};
use net_api::ask::{MAX_ABOUT, answer, read_question};
use net_api::limit::{Limit, Rate, owner};
use net_api::{MAX_DATAGRAM, Transport};
use siphasher::sip::SipHasher24;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

/// A cookie is good for at least one of these and at most two.
const COOKIE_LIFETIME: Duration = Duration::from_secs(10);
/// Cookies, whose receiver may be forged.
const HELLOS: Rate = Rate {
    burst: 32.0,
    per_second: 10.0,
};
const ALL_HELLOS: Rate = Rate {
    burst: 1000.0,
    per_second: 10_000.0,
};
/// Handshakes, which are the costly part.
const STARTS: Rate = Rate {
    burst: 16.0,
    per_second: 1.0,
};
const ALL_STARTS: Rate = Rate {
    burst: 64.0,
    per_second: 32.0,
};
/// Answers to people who look for a server, who may be forged too.
const QUESTIONS: Rate = Rate {
    burst: 32.0,
    per_second: 8.0,
};
const ALL_QUESTIONS: Rate = Rate {
    burst: 1000.0,
    per_second: 2000.0,
};
/// A silent connection is forgotten after this long. It must be longer than the
/// game keeps a silent player, or someone else at the same address could get
/// packets that are meant for that player.
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_CONNECTIONS: usize = 1024;
const MAX_CONNECTIONS_PER_ADDRESS: usize = 32;

struct Connection {
    channel: Channel,
    id: [u8; 8],
    /// To repeat it if it was lost. `None` once the client has used the
    /// connection, which proves that it has the keys.
    reply: Option<[u8; REPLY_NOISE]>,
    heard: Duration,
}

/// What a packet was good for.
enum Outcome {
    /// Something for the game, of this size.
    Payload(usize),
    /// A part of a handshake.
    Handled,
    Refused,
}

pub struct Host {
    transport: Box<dyn Transport>,
    key: ServerKey,
    /// Makes cookies that nobody else can.
    secret: [u8; 16],
    clock: Box<dyn Fn() -> Duration>,
    hellos: Limit,
    starts: Limit,
    questions: Limit,
    /// For whoever asks. Nobody gets an answer while it is empty.
    about: Vec<u8>,
    connections_per_address: usize,
    connections: HashMap<SocketAddr, Connection>,
}

impl Host {
    /// `clock` counts from any fixed moment.
    pub fn new(
        transport: Box<dyn Transport>,
        key: ServerKey,
        clock: Box<dyn Fn() -> Duration>,
    ) -> io::Result<Self> {
        Ok(Self {
            transport,
            key,
            secret: random()?,
            clock,
            hellos: Limit::new(HELLOS, ALL_HELLOS),
            starts: Limit::new(STARTS, ALL_STARTS),
            questions: Limit::new(QUESTIONS, ALL_QUESTIONS),
            about: Vec::new(),
            connections_per_address: MAX_CONNECTIONS_PER_ADDRESS,
            connections: HashMap::new(),
        })
    }

    /// Proves that whoever sends it back receives packets at this address.
    fn cookie(&self, address: SocketAddr, id: [u8; 8], period: u64) -> [u8; 8] {
        let mut hasher = SipHasher24::new_with_key(&self.secret);
        (address, id, period).hash(&mut hasher);
        hasher.finish().to_le_bytes()
    }

    fn handle(&mut self, from: SocketAddr, packet: &[u8], buffer: &mut [u8]) -> Outcome {
        let now = (self.clock)();
        if let Some(number) = read_question(packet) {
            return self.tell(from, number, now);
        }
        let period = now.as_secs() / COOKIE_LIFETIME.as_secs();
        match Message::decode(packet) {
            Some(Message::Data { counter, encrypted }) => {
                let Some(connection) = self.connections.get_mut(&from) else {
                    return Outcome::Refused;
                };
                let Some(size) = connection.channel.open(counter, encrypted, buffer) else {
                    return Outcome::Refused;
                };
                connection.heard = now;
                connection.reply = None;
                Outcome::Payload(size)
            }
            Some(Message::Hello { id }) => {
                if !self.hellos.take(from.ip(), now) {
                    return Outcome::Refused;
                }
                let cookie = self.cookie(from, id, period);
                self.answer(from, &Message::Cookie { id, cookie })
            }
            Some(Message::Start { id, cookie, noise }) => {
                let mut periods = [Some(period), period.checked_sub(1)].into_iter().flatten();
                match periods.any(|period| self.cookie(from, id, period) == cookie) {
                    true => self.start(from, id, &noise, now),
                    false => Outcome::Refused,
                }
            }
            _ => Outcome::Refused,
        }
    }

    fn start(
        &mut self,
        from: SocketAddr,
        id: [u8; 8],
        question: &[u8; START_NOISE],
        now: Duration,
    ) -> Outcome {
        self.connections
            .retain(|_, c| now.saturating_sub(c.heard) < TIMEOUT);
        match self.connections.get(&from) {
            Some(Connection { reply: None, .. }) => return Outcome::Refused, // In use.
            Some(Connection {
                reply: Some(noise),
                id: same,
                ..
            }) if *same == id => {
                let noise = *noise;
                return match self.hellos.take(from.ip(), now) {
                    true => self.answer(from, &Message::Reply { id, noise }),
                    false => Outcome::Refused,
                };
            }
            _ => {}
        }
        if !self.has_room(from) || !self.starts.take(from.ip(), now) {
            return Outcome::Refused;
        }
        let (channel, noise) = match self.shake_hands(id, question) {
            Ok(done) => done,
            Err(error) => {
                tracing::debug!(%error, "a handshake failed");
                return Outcome::Refused;
            }
        };
        let connection = Connection {
            channel,
            id,
            reply: Some(noise),
            heard: now,
        };
        self.connections.insert(from, connection);
        self.answer(from, &Message::Reply { id, noise })
    }

    /// Whether one address, or one customer's part of IPv6, has few enough
    /// connections. Programs on this computer may have all.
    fn has_room(&self, from: SocketAddr) -> bool {
        let others = self.connections.keys().filter(|a| **a != from);
        let same = others.clone().filter(|a| owner(a.ip()) == owner(from.ip()));
        others.count() < MAX_CONNECTIONS
            && (from.ip().to_canonical().is_loopback()
                || same.count() < self.connections_per_address)
    }

    fn shake_hands(
        &self,
        id: [u8; 8],
        question: &[u8],
    ) -> Result<(Channel, [u8; REPLY_NOISE]), snow::Error> {
        let prologue = prologue(id);
        let builder = noise(&prologue)?.local_private_key(self.key.private())?;
        let mut handshake = builder.build_responder()?;
        handshake.read_message(question, &mut [])?;
        let mut reply = [0; REPLY_NOISE];
        handshake.write_message(&[], &mut reply)?;
        Ok((Channel::new(handshake)?, reply))
    }

    fn answer(&mut self, to: SocketAddr, message: &Message) -> Outcome {
        self.send_open(to, &message.encode())
    }

    /// Answers a question, without a connection.
    fn tell(&mut self, to: SocketAddr, number: u64, now: Duration) -> Outcome {
        if self.about.is_empty() || !self.questions.take(to.ip(), now) {
            return Outcome::Refused;
        }
        self.send_open(to, &answer(number, &self.about))
    }

    fn send_open(&mut self, to: SocketAddr, packet: &[u8]) -> Outcome {
        match self.transport.send(to, packet) {
            Ok(()) => Outcome::Handled,
            Err(_) => Outcome::Refused,
        }
    }
}

impl Transport for Host {
    /// Without a connection, the packet is lost.
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        let Some(connection) = self.connections.get_mut(&to) else {
            return Ok(());
        };
        let packet = connection.channel.seal(packet)?;
        self.transport.send(to, &packet)
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        let mut packet = [0; MAX_DATAGRAM + 1];
        // The limits on handshakes and questions also end this loop.
        while let Some((size, from)) = self.transport.receive(&mut packet)? {
            match self.handle(from, &packet[..size], buffer) {
                Outcome::Payload(size) => return Ok(Some((size, from))),
                Outcome::Refused => return Ok(Some((0, from))),
                Outcome::Handled => {}
            }
        }
        Ok(None)
    }

    fn address(&self) -> io::Result<SocketAddr> {
        self.transport.address()
    }

    /// The limit on cookies stays, because their receiver may be forged.
    fn make_room(&mut self, per_address: usize) {
        self.starts = Limit::new(STARTS.with_room_for(per_address), ALL_STARTS);
        self.connections_per_address = MAX_CONNECTIONS_PER_ADDRESS + per_address;
    }

    fn tell_about(&mut self, about: &[u8]) {
        // An answer must never be larger than its question.
        let fits = about.len() <= MAX_ABOUT;
        self.about = if fits { about.to_vec() } else { Vec::new() };
    }
}
