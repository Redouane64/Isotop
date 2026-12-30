// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A connection after its handshake.

use crate::wire::{Message, TAG};
use snow::{HandshakeState, StatelessTransportState};
use std::io;

pub struct Channel {
    noise: StatelessTransportState,
    sent: u64,
    received: Window,
}

impl Channel {
    pub fn new(handshake: HandshakeState) -> Result<Self, snow::Error> {
        Ok(Self {
            noise: handshake.into_stateless_transport_mode()?,
            sent: 0,
            received: Window::default(),
        })
    }

    pub fn seal(&mut self, payload: &[u8]) -> io::Result<Vec<u8>> {
        if payload.len() > net_api::MAX_PACKET {
            return Err(io::Error::other("the packet is too long"));
        }
        let counter = self.sent;
        // A number must never be used twice with the same key.
        self.sent += 1;
        let mut encrypted = vec![0; payload.len() + TAG];
        self.noise
            .write_message(counter, payload, &mut encrypted)
            .map_err(io::Error::other)?;
        let encrypted = &encrypted;
        Ok(Message::Data { counter, encrypted }.encode())
    }

    /// Writes the content and returns its size, unless the packet is a repeated,
    /// very late, changed or forged one, or too long for `payload`.
    pub fn open(&mut self, counter: u64, encrypted: &[u8], payload: &mut [u8]) -> Option<usize> {
        if !self.received.is_new(counter) {
            return None;
        }
        let size = self.noise.read_message(counter, encrypted, payload).ok()?;
        // Only now, or a forged number would shut out real packets.
        self.received.add(counter);
        Some(size)
    }
}

/// Which packets have arrived: the last one, and those shortly before it.
#[derive(Default)]
struct Window {
    /// One more than the highest number.
    next: u64,
    /// Bit `n` is for the packet `n` before the highest one.
    seen: u128,
}

impl Window {
    fn is_new(&self, counter: u64) -> bool {
        match self
            .next
            .checked_sub(1)
            .and_then(|last| last.checked_sub(counter))
        {
            None => counter != u64::MAX, // Later than all, and Noise has no such number.
            Some(ago) => ago < u128::BITS.into() && self.seen >> ago & 1 == 0,
        }
    }

    /// Only for a number that is new.
    fn add(&mut self, counter: u64) {
        if counter >= self.next {
            let ahead = counter - self.next + 1;
            let shift = u32::try_from(ahead).unwrap_or(u32::MAX);
            self.seen = self.seen.checked_shl(shift).unwrap_or(0);
            self.next = counter + 1;
        }
        self.seen |= 1 << (self.next - 1 - counter);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which of these a window takes, in this order.
    fn taken(counters: &[u64]) -> Vec<u64> {
        let mut window = Window::default();
        let mut taken = counters.to_vec();
        taken.retain(|&counter| {
            let new = window.is_new(counter);
            if new {
                window.add(counter);
            }
            new
        });
        taken
    }

    #[test]
    fn every_packet_counts_once_in_any_order() {
        assert_eq!(taken(&[0, 0, 2, 1, 2, 1, 0, 3]), [0, 2, 1, 3]);
        assert_eq!(taken(&[5, 5, 0, 0]), [5, 0]);
    }

    #[test]
    fn very_late_packets_are_refused() {
        assert_eq!(taken(&[200, 73, 72, 73, 199]), [200, 73, 199]);
        assert_eq!(taken(&[3, 3 + 128, 3, 4, 4]), [3, 131, 4]);
        let last = u64::MAX - 1;
        assert_eq!(
            taken(&[1, last, 1, last, u64::MAX, last - 1]),
            [1, last, last - 1]
        );
    }
}
