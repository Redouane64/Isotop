// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the game and whatever carries its packets.
//!
//! Packets may be lost, repeated, reordered or forged. The game's own protocol
//! deals with all of that, so a transport only has to deliver what it can.

use std::io;
use std::net::SocketAddr;

/// Larger packets risk being dropped on the way through the internet.
pub const MAX_PACKET: usize = 1200;

/// Sends and receives without ever waiting. A transport that does not use IP
/// addresses makes up one for each peer and keeps it for as long as they talk.
pub trait Transport {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()>;
    /// `Ok(None)` when nothing has arrived. Longer packets than the buffer are
    /// dropped or cut short.
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>>;
}
