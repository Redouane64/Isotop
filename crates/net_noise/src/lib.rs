// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Encrypted and authenticated packets, over any other transport.
//!
//! The cryptography is the Noise protocol (`Noise_NX_25519_ChaChaPoly_BLAKE2s`)
//! from the `snow` library. This crate decides whom to talk to, keeps the keys,
//! numbers the packets and limits what strangers can make a server do:
//!
//! ```text
//! client                     server
//! Hello      ------------>              remembers nothing
//!            <------------   Cookie
//! Start      ------------>              the address is confirmed
//!            <------------   Reply      proves that it has the server's key
//! Data       <----------->   Data
//! ```
//!
//! A client that waits for an answer repeats its question when the game repeats
//! its own, so this crate needs neither a thread nor a timer.

mod channel;
mod guest;
mod host;
mod keys;
mod wire;

pub use guest::Guest;
pub use host::Host;
pub use keys::ServerKey;
pub use wire::Message;

use modules::{Module, Provides, RegisterError, Registry};
use net_api::{Secure, SecureConnections, Server, Transport};
use std::io;
use std::path::Path;
use std::time::Instant;

const PATTERN: &str = "Noise_NX_25519_ChaChaPoly_BLAKE2s";

/// Both sides must agree on everything in here, or the handshake fails.
fn noise(prologue: &[u8]) -> Result<snow::Builder<'_>, snow::Error> {
    snow::Builder::new(PATTERN.parse()?).prologue(prologue)
}

fn prologue(id: [u8; 8]) -> Vec<u8> {
    [&b"isotope"[..], &[wire::FORMAT], &id].concat()
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

struct Noise;

impl Secure for Noise {
    fn host(
        &self,
        transport: Box<dyn Transport>,
        folder: &Path,
    ) -> io::Result<(Box<dyn Transport>, String)> {
        let key = ServerKey::load(folder)?;
        let fingerprint = key.fingerprint();
        let start = Instant::now();
        let host = Host::new(transport, key, Box::new(move || start.elapsed()))?;
        Ok((Box::new(host), fingerprint))
    }

    fn join(
        &self,
        transport: Box<dyn Transport>,
        server: Server,
    ) -> io::Result<Box<dyn Transport>> {
        Ok(Box::new(Guest::new(transport, server)?))
    }
}

pub struct NoiseModule;

impl Module for NoiseModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "net_noise",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("secure connections")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(SecureConnections(Box::new(Noise)))
    }
}
