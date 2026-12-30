// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A bad connection, for several tests.

use net_api::Transport;
use net_memory::Endpoint;
use std::io;
use std::net::SocketAddr;

/// Once connected, loses every third packet, and delivers the others twice and
/// out of order.
pub struct Unreliable {
    inner: Endpoint,
    waiting: Vec<(Vec<u8>, SocketAddr)>,
    received: usize,
    delivered: usize,
}

impl Unreliable {
    pub fn new(inner: Endpoint) -> Self {
        Self {
            inner,
            waiting: Vec::new(),
            received: 0,
            delivered: 0,
        }
    }
}

impl Transport for Unreliable {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        self.inner.send(to, packet)
    }
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        while let Some((size, from)) = self.inner.receive(buffer)? {
            self.received += 1;
            if self.received <= 10 {
                return Ok(Some((size, from)));
            }
            if !self.received.is_multiple_of(3) {
                let packet = (buffer[..size].to_vec(), from);
                self.waiting.extend([packet.clone(), packet]);
            }
        }
        // A few always stay behind, to arrive after newer ones.
        if self.waiting.len() <= 4 {
            return Ok(None);
        }
        self.delivered += 1;
        let next = self.delivered * 7 % self.waiting.len();
        let (packet, from) = self.waiting.remove(next);
        buffer[..packet.len()].copy_from_slice(&packet);
        Ok(Some((packet.len(), from)))
    }
    fn address(&self) -> io::Result<SocketAddr> {
        Transport::address(&self.inner)
    }
}
