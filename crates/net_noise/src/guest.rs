// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The player's side.

use crate::channel::Channel;
use crate::keys::{Trust, fingerprint};
use crate::wire::{Message, REPLY_NOISE, START_NOISE};
use crate::{noise, prologue, random};
use net_api::{MAX_DATAGRAM, Server, Transport};
use snow::HandshakeState;
use std::io;
use std::net::SocketAddr;

pub struct Guest {
    transport: Box<dyn Transport>,
    server: SocketAddr,
    trust: Trust,
    id: [u8; 8],
    question: [u8; START_NOISE],
    cookie: Option<[u8; 8]>,
    /// The game's last packet, which leaves as soon as it can be encrypted.
    waiting: Option<Vec<u8>>,
    /// Until the server has answered.
    handshake: Option<Box<HandshakeState>>,
    /// Once the server has shown the right key.
    channel: Option<Channel>,
}

impl Guest {
    pub fn new(transport: Box<dyn Transport>, server: Server) -> io::Result<Self> {
        let id = random()?;
        let mut question = [0; START_NOISE];
        let mut start = || {
            let prologue = prologue(id);
            let mut handshake = noise(&prologue)?.build_initiator()?;
            handshake.write_message(&[], &mut question)?;
            Ok::<_, snow::Error>(handshake)
        };
        let handshake = start().map_err(io::Error::other)?;
        Ok(Self {
            transport,
            server: server.address,
            trust: Trust::new(&server)?,
            id,
            question,
            cookie: None,
            waiting: None,
            handshake: Some(Box::new(handshake)),
            channel: None,
        })
    }

    /// Asks, again if necessary, for what is missing.
    fn ask(&mut self) -> io::Result<()> {
        let (id, noise) = (self.id, self.question);
        let message = match self.cookie {
            Some(cookie) => Message::Start { id, cookie, noise },
            None => Message::Hello { id },
        };
        self.transport.send(self.server, &message.encode())
    }

    /// Returns the size of what is for the game, or 0.
    fn handle(&mut self, packet: &[u8], buffer: &mut [u8]) -> io::Result<usize> {
        match (Message::decode(packet), &mut self.channel) {
            (Some(Message::Data { counter, encrypted }), Some(channel)) => {
                return Ok(channel.open(counter, encrypted, buffer).unwrap_or(0));
            }
            (Some(Message::Cookie { id, cookie }), None) if id == self.id => {
                self.cookie = Some(cookie);
                self.ask()?;
            }
            (Some(Message::Reply { id, noise }), None) if id == self.id => self.join(&noise)?,
            _ => {}
        }
        Ok(0)
    }

    fn join(&mut self, reply: &[u8; REPLY_NOISE]) -> io::Result<()> {
        // Noise checks that whoever answers has the key that it shows. A forged
        // answer changes nothing, and the real one can still come.
        let shown = self.handshake.take_if(|handshake| {
            let read = handshake.read_message(reply, &mut []);
            read.is_ok()
        });
        let Some(handshake) = shown else {
            return Ok(());
        };
        let key = handshake.get_remote_static().unwrap_or_default();
        self.trust.check(&fingerprint(key))?;
        self.channel = Some(Channel::new(*handshake).map_err(io::Error::other)?);
        match self.waiting.take() {
            Some(packet) => self.send(self.server, &packet),
            None => Ok(()),
        }
    }
}

impl Transport for Guest {
    /// Only the server can be reached.
    fn send(&mut self, _: SocketAddr, packet: &[u8]) -> io::Result<()> {
        let Some(channel) = &mut self.channel else {
            self.waiting = Some(packet.to_vec());
            return self.ask();
        };
        let packet = channel.seal(packet)?;
        self.transport.send(self.server, &packet)
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        let mut packet = [0; MAX_DATAGRAM + 1];
        let Some((size, from)) = self.transport.receive(&mut packet)? else {
            return Ok(None);
        };
        let size = match from == self.server {
            true => self.handle(&packet[..size], buffer)?,
            false => 0,
        };
        Ok(Some((size, from)))
    }

    fn address(&self) -> io::Result<SocketAddr> {
        self.transport.address()
    }
}
