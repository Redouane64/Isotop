// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the client and the server must agree on.

pub mod protocol;

use std::hash::Hasher;

/// The server moves the world this many times a second, and a client sends one
/// command for each of them.
pub const TICKS_PER_SECOND: u32 = 60;
pub const TICK_SECONDS: f32 = 1.0 / TICKS_PER_SECOND as f32;
pub const DEFAULT_PORT: u16 = 27500;

/// Tells two versions of a map apart. It protects from mistakes, not attacks.
pub fn checksum(map_file: &[u8]) -> u64 {
    let mut hasher = siphasher::sip::SipHasher13::new();
    hasher.write(map_file);
    hasher.finish()
}
