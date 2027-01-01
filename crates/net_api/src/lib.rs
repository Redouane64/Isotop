// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the game and whatever carries its packets.
//!
//! Packets may be lost, repeated, reordered or forged. The game's own protocol
//! deals with all of that, so a transport only has to deliver what it can.
//! Between computers, [`Secure`] adds that nobody else reads or changes them.

pub mod ask;
pub mod call;
pub mod limit;
pub mod slow;

use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::{fmt, io};

/// Larger packets risk being dropped on the way through the internet.
pub const MAX_DATAGRAM: usize = 1200;
/// The largest packet of the game. The rest is for what [`Secure`] adds.
pub const MAX_PACKET: usize = MAX_DATAGRAM - 25;

/// Sends and receives without ever waiting. A transport that does not use IP
/// addresses makes up one for each peer and keeps it for as long as they talk.
pub trait Transport {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()>;
    /// `Ok(None)` when nothing has arrived. Longer packets than the buffer are
    /// dropped or cut short. An empty packet can stand for one that was refused,
    /// so that whoever counts and limits packets knows about it. [`Untrusted`]
    /// is the only error that cannot pass.
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>>;
    /// Where it listens.
    fn address(&self) -> io::Result<SocketAddr>;
    /// Makes room for so many more peers at each address than usual, if this transport
    /// limits them. 0 is as at the start.
    fn make_room(&mut self, _per_address: usize) {}
    /// From now on, tells this to whoever asks for it with an [`ask::question`], or nothing
    /// if it is empty. It is at most [`ask::MAX_ABOUT`] bytes, and no secret. Only one that
    /// [`Secure::host`] made does so.
    fn tell_about(&mut self, _about: &[u8]) {}
}

pub trait Network {
    /// Starts to listen. Port 0 picks a free one. A network that does not use IP
    /// addresses ignores this one.
    fn open(&self, address: SocketAddr) -> io::Result<Box<dyn Transport>>;
    /// Opens what reaches all computers nearby at once. `None` if this network can't.
    fn open_nearby(&self) -> io::Result<Option<Nearby>> {
        Ok(None)
    }
}

/// From [`Network::open_nearby`].
pub struct Nearby {
    pub transport: Box<dyn Transport>,
    /// What is sent to one of these reaches every computer of a network that this one is
    /// in, or this one itself.
    pub everyone: Vec<IpAddr>,
    /// The addresses that this computer has there.
    pub own: Vec<IpAddr>,
}

/// What a module registers to reach other computers. It protects nothing by
/// itself.
pub struct OnlineNetwork(pub Box<dyn Network>);

/// Encrypts and authenticates what goes through another transport.
pub trait Secure {
    /// For a server. Its key is in this folder. Both are made if they are missing.
    /// Also returns the key's fingerprint, which players can check.
    fn host(
        &self,
        transport: Box<dyn Transport>,
        folder: &Path,
    ) -> io::Result<(Box<dyn Transport>, String)>;
    /// For a player.
    fn join(&self, transport: Box<dyn Transport>, server: Server)
    -> io::Result<Box<dyn Transport>>;
}

/// The server that a player wants, and how to recognise it.
pub struct Server<'a> {
    pub address: SocketAddr,
    /// What the player calls it. Its key is remembered under this name.
    pub name: &'a str,
    /// The key it must have. Without one, it must have the same as last time.
    pub fingerprint: Option<&'a str>,
    /// Where to remember keys. Without one, every server is new.
    pub folder: Option<&'a Path>,
    /// Refuses a server that is new, unless it comes with a fingerprint. For secrets
    /// that a false server must not get.
    pub must_be_known: bool,
}

/// What a module registers to protect packets between computers.
pub struct SecureConnections(pub Box<dyn Secure>);

/// Inside an [`io::Error`]: the server is not the one that the player wants.
/// It says why, and what the player can do.
#[derive(Debug)]
pub struct Untrusted(pub String);

impl fmt::Display for Untrusted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Untrusted {}

/// What a module registers to connect a client and a server in one program.
pub struct LocalNetwork(pub Box<dyn Network>);
