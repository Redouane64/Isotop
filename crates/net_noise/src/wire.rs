// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the packets look like. The first byte is the kind.

/// Raise this when the packets or the handshake change.
pub const FORMAT: u8 = 1;
/// Questions are padded, so that no answer is larger.
const HELLO_SIZE: usize = 64;
const START_SIZE: usize = 128;
/// The client's one-time key.
pub const START_NOISE: usize = 32;
/// The server's one-time key, its encrypted lasting key, and two checksums.
pub const REPLY_NOISE: usize = 96;
/// The checksum that encryption adds.
pub const TAG: usize = 16;

const HELLO: u8 = 1;
const COOKIE: u8 = 2;
const START: u8 = 3;
const REPLY: u8 = 4;
const DATA: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message<'a> {
    /// The id is random, and marks the answers to this client's own questions.
    Hello {
        id: [u8; 8],
    },
    Cookie {
        id: [u8; 8],
        cookie: [u8; 8],
    },
    Start {
        id: [u8; 8],
        cookie: [u8; 8],
        noise: [u8; START_NOISE],
    },
    Reply {
        id: [u8; 8],
        noise: [u8; REPLY_NOISE],
    },
    /// Number `counter` in its direction. The rest is encrypted.
    Data {
        counter: u64,
        encrypted: &'a [u8],
    },
}

impl<'a> Message<'a> {
    pub fn encode(&self) -> Vec<u8> {
        let padded = |parts: &[&[u8]], size| {
            let mut packet = parts.concat();
            packet.resize(size, 0);
            packet
        };
        match self {
            Self::Hello { id } => padded(&[&[HELLO, FORMAT], id], HELLO_SIZE),
            Self::Cookie { id, cookie } => [&[COOKIE], &id[..], cookie].concat(),
            Self::Start { id, cookie, noise } => {
                padded(&[&[START, FORMAT], id, cookie, noise], START_SIZE)
            }
            Self::Reply { id, noise } => [&[REPLY], &id[..], noise].concat(),
            Self::Data { counter, encrypted } => {
                [&[DATA], &counter.to_le_bytes()[..], encrypted].concat()
            }
        }
    }

    pub fn decode(packet: &'a [u8]) -> Option<Self> {
        let (&kind, rest) = packet.split_first()?;
        let own_format = |size| {
            let rest = rest.strip_prefix(&[FORMAT])?;
            (packet.len() == size).then_some(rest)
        };
        match kind {
            HELLO => {
                let (id, _) = own_format(HELLO_SIZE)?.split_first_chunk()?;
                Some(Self::Hello { id: *id })
            }
            COOKIE => {
                let (id, rest) = rest.split_first_chunk()?;
                let cookie = rest.try_into().ok()?;
                Some(Self::Cookie { id: *id, cookie })
            }
            START => {
                let (id, rest) = own_format(START_SIZE)?.split_first_chunk()?;
                let (cookie, rest) = rest.split_first_chunk()?;
                let (noise, _) = rest.split_first_chunk()?;
                Some(Self::Start {
                    id: *id,
                    cookie: *cookie,
                    noise: *noise,
                })
            }
            REPLY => {
                let (id, rest) = rest.split_first_chunk()?;
                let noise = rest.try_into().ok()?;
                Some(Self::Reply { id: *id, noise })
            }
            DATA => {
                let (counter, encrypted) = rest.split_first_chunk()?;
                let counter = u64::from_le_bytes(*counter);
                (encrypted.len() >= TAG).then_some(Self::Data { counter, encrypted })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_answer_is_larger_than_its_question() {
        let (id, cookie) = ([1; 8], [2; 8]);
        let hello = Message::Hello { id }.encode();
        assert!(Message::Cookie { id, cookie }.encode().len() <= hello.len());
        let noise = [3; START_NOISE];
        let start = Message::Start { id, cookie, noise }.encode();
        let noise = [4; REPLY_NOISE];
        assert!(Message::Reply { id, noise }.encode().len() <= start.len());
    }

    #[test]
    fn the_largest_packet_fits() {
        let encrypted = &[0; net_api::MAX_PACKET + TAG];
        let packet = Message::Data {
            counter: 1,
            encrypted,
        }
        .encode();
        assert_eq!(packet.len(), net_api::MAX_DATAGRAM);
    }
}
