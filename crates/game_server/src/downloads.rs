// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Sends the game to people who don't have it. They need no place in the game, only a
//! token, and the server remembers nothing about them: they ask for every piece that they
//! still miss.

use crate::Server;
use crate::abuse::Dropped;
use game_shared::protocol::{MAX_DOWNLOAD, MAX_OFFER_TEXT, Offer, PIECE_BYTES, ToClient};
use net_api::limit::{Limit, Rate};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

/// Packets that ask for something. Each can ask for 64 pieces, so a real client needs far
/// fewer. More count as a flood.
const REQUESTS: Rate = Rate {
    burst: 64.0,
    per_second: 200.0,
};
const ALL_REQUESTS: Rate = Rate {
    burst: 512.0,
    per_second: 4000.0,
};
/// Answers that say what the server offers. They don't share the limit of the pieces, so
/// that newcomers get one while others download.
const OFFERS: Rate = Rate {
    burst: 8.0,
    per_second: 2.0,
};
const ALL_OFFERS: Rate = Rate {
    burst: 64.0,
    per_second: 32.0,
};
/// At most, and never more than half of what all may have together, so that one download
/// leaves room for others.
const PIECES: Rate = Rate {
    burst: 128.0,
    per_second: 1000.0,
};
/// Pieces in one update. The ticks wait for them, and the system's queue for sending
/// has room for only about 90 before it loses packets, also those of the players.
const MAX_PIECES: u32 = 64;
/// How soon to look for requests again after sending pieces, so that they go out in many
/// small bunches.
const PAUSE: Duration = Duration::from_millis(4);

/// A game that players can download.
pub struct Download {
    pub offer: Offer,
    /// The file that `offer` describes, with from 1 to [`MAX_DOWNLOAD`] bytes.
    pub bytes: Arc<[u8]>,
}

pub(crate) struct Downloads {
    offered: Option<Offered>,
    requests: Limit,
    offers: Limit,
    /// How many pieces this update may still send.
    left: u32,
}

struct Offered {
    download: Download,
    pieces: Limit,
}

impl Default for Downloads {
    fn default() -> Self {
        Self {
            offered: None,
            requests: Limit::new(REQUESTS, ALL_REQUESTS),
            offers: Limit::new(OFFERS, ALL_OFFERS),
            left: MAX_PIECES,
        }
    }
}

impl Downloads {
    pub fn start_update(&mut self) {
        self.left = MAX_PIECES;
    }

    /// The longest time until the next update.
    pub fn pause(&self) -> Option<Duration> {
        (self.left < MAX_PIECES).then_some(PAUSE)
    }
}

impl Server {
    /// Lets anyone download this, with at most so many bytes per second for all of them
    /// together. Choose less than the connection can carry, or players lose packets. It
    /// replaces what was offered before.
    pub fn offer(&mut self, mut download: Download, per_second: u32) {
        let offer = &mut download.offer;
        debug_assert_eq!(offer.size, download.bytes.len() as u64);
        debug_assert!((1..=MAX_DOWNLOAD).contains(&offer.size));
        for text in [
            &mut offer.name,
            &mut offer.version,
            &mut offer.author,
            &mut offer.license,
        ] {
            text.truncate(text.floor_char_boundary(MAX_OFFER_TEXT));
        }
        tracing::info!(size = offer.size, per_second, "offering a download");
        let pieces_per_second = per_second as f32 / PIECE_BYTES as f32;
        let all_pieces = Rate {
            burst: (pieces_per_second / 8.0).max(64.0),
            per_second: pieces_per_second,
        };
        let pieces = Rate {
            per_second: PIECES.per_second.min(pieces_per_second / 2.0),
            ..PIECES
        };
        self.downloads.offered = Some(Offered {
            download,
            pieces: Limit::new(pieces, all_pieces),
        });
    }

    /// Says what the server offers.
    pub(crate) fn answer_offer(&mut self, to: SocketAddr, nonce: u64) -> Result<(), Dropped> {
        self.take_request(to)?;
        self.send_offer(to, nonce);
        Ok(())
    }

    /// Sends the pieces that a client asks for, as many as the limits allow. The rest is
    /// not a flood: a client only finds out how fast it can go by asking for more.
    pub(crate) fn fetch(
        &mut self,
        to: SocketAddr,
        nonce: u64,
        id: u64,
        first: u32,
        wanted: u64,
    ) -> Result<(), Dropped> {
        self.take_request(to)?;
        let offered = self.downloads.offered.as_ref();
        let Some(offered) = offered.filter(|o| o.download.offer.id() == id) else {
            self.send_offer(to, nonce);
            return Ok(());
        };
        let file = Arc::clone(&offered.download.bytes);
        for bit in (0..u64::BITS).filter(|bit| wanted >> bit & 1 == 1) {
            let Some(index) = first.checked_add(bit) else {
                break;
            };
            let Some(bytes) = file.chunks(PIECE_BYTES).nth(index as usize) else {
                break;
            };
            if !self.take_piece(to) {
                break;
            }
            let bytes = bytes.to_vec();
            let piece = ToClient::Piece {
                nonce,
                id,
                index,
                bytes,
            };
            self.send(to, &piece);
        }
        Ok(())
    }

    fn take_request(&mut self, from: SocketAddr) -> Result<(), Dropped> {
        if self.is_banned(from.ip()) {
            return Err(Dropped::Excessive);
        }
        match self.downloads.requests.take(from.ip(), self.now) {
            true => Ok(()),
            false => Err(Dropped::Excessive),
        }
    }

    fn take_piece(&mut self, to: SocketAddr) -> bool {
        let Downloads { offered, left, .. } = &mut self.downloads;
        let Some(offered) = offered.as_mut().filter(|_| *left > 0) else {
            return false;
        };
        let allowed = offered.pieces.take(to.ip(), self.now);
        *left -= u32::from(allowed);
        allowed
    }

    /// Without an answer, the client asks again.
    fn send_offer(&mut self, to: SocketAddr, nonce: u64) {
        if self.downloads.offers.take(to.ip(), self.now) {
            let offered = self.downloads.offered.as_ref();
            let offer = offered.map(|o| o.download.offer.clone());
            self.send(to, &ToClient::Offer { nonce, offer });
        }
    }
}
