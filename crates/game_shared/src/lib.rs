// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the client and the server must agree on.

pub mod protocol;

use std::hash::Hasher;

/// The server moves the world this many times a second, and a client sends one
/// command for each of them.
pub const TICKS_PER_SECOND: u32 = 60;
pub const TICK_SECONDS: f32 = 1.0 / TICKS_PER_SECOND as f32;
/// How far from their eyes players can use things, in metres.
pub const USE_REACH: f32 = 2.0;
pub const DEFAULT_PORT: u16 = 27500;

/// Tells two versions of a map apart. It protects from mistakes, not attacks.
/// Both kinds of line ends count as the same, because Git converts them.
pub fn checksum(map_file: &[u8]) -> u64 {
    let mut hasher = siphasher::sip::SipHasher13::new();
    let mut lines = map_file.split(|byte| *byte == b'\n').peekable();
    while let Some(line) = lines.next() {
        if lines.peek().is_some() {
            hasher.write(line.strip_suffix(b"\r").unwrap_or(line));
            hasher.write(b"\n");
        } else {
            hasher.write(line);
        }
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::checksum;

    #[test]
    fn a_checksum_ignores_only_the_kind_of_line_ends() {
        let map = checksum(b"a\n\nb\n");
        assert_eq!(map, checksum(b"a\r\n\r\nb\r\n"));
        for other in ["a\nb\n", "a\n\nb", "a\r\nb\r\n", "a\n\nb\n\r", "a\n\nc\n"] {
            assert_ne!(map, checksum(other.as_bytes()), "{other:?}");
        }
    }
}
