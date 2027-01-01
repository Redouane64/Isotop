// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Asks a server which game it offers, and downloads it.
//!
//! The file comes in pieces, which can be lost or arrive in any order. As TCP does, the
//! client keeps a number of them under way that grows while they arrive and halves when
//! some are lost. Nothing here checks what is in the file: whoever puts it together
//! compares it with [`Offer::sha256`].

use crate::session::{PAUSE, RESEND, SessionError, TIMEOUT, messages_from};
use game_shared::protocol::*;
use net_api::Transport;
use net_api::limit::{Allowance, Rate};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::ops::RangeInclusive;
use std::time::Duration;

/// A token is good for at least twice as long.
const RENEW: Duration = Duration::from_secs(5);
/// Pieces under way.
const WINDOW: RangeInclusive<f32> = 16.0..=256.0;
/// From the first missing piece on, so many can be under way or wait for those before
/// them. It also counts those that nobody has taken yet, so it limits the memory.
const MAX_AHEAD: usize = 512;
/// A server gives each address up to 1000 per second and ignores the rest. What is asked
/// for at once also arrives at once, and some systems keep only about 60 packets for a
/// program between two frames.
const PIECES: Rate = Rate {
    burst: 48.0,
    per_second: 980.0,
};
/// Programs that draw faster than this would send a packet for every piece.
const MIN_GAP: Duration = Duration::from_millis(10);
/// In one [`ToServer::Fetch`].
const PIECES_PER_FETCH: u32 = u64::BITS;
/// How long a piece may take before it counts as lost. The first is for the time until the
/// round trip is known.
const FIRST_PATIENCE: Duration = Duration::from_secs(1);
const PATIENCE: RangeInclusive<Duration> = Duration::from_millis(100)..=Duration::from_secs(2);

/// One conversation with a server that is about a download, not about playing.
pub struct Transfer {
    transport: Box<dyn Transport>,
    server: SocketAddr,
    /// Marks the answers to this transfer's own requests.
    nonce: u64,
    token: Option<u64>,
    next_hello: Duration,
    next_ask: Duration,
    updated: Option<Duration>,
    /// The last answer that brought this further.
    helped: Duration,
    offer: Option<Option<Offer>>,
    /// `None` if only the offer is wanted.
    download: Option<Download>,
}

impl Transfer {
    /// Finds out what the server offers.
    pub fn ask(
        transport: Box<dyn Transport>,
        server: SocketAddr,
    ) -> Result<Self, getrandom::Error> {
        Self::new(transport, server, None, None)
    }

    /// Downloads what the server offers. The caller has the bytes before `from` already.
    pub fn fetch(
        transport: Box<dyn Transport>,
        server: SocketAddr,
        offer: Offer,
        from: u64,
    ) -> Result<Self, getrandom::Error> {
        let download = Download::new(&offer, from);
        Self::new(transport, server, Some(Some(offer)), Some(download))
    }

    fn new(
        transport: Box<dyn Transport>,
        server: SocketAddr,
        offer: Option<Option<Offer>>,
        download: Option<Download>,
    ) -> Result<Self, getrandom::Error> {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce)?;
        Ok(Self {
            transport,
            server,
            nonce: u64::from_le_bytes(nonce),
            token: None,
            next_hello: Duration::ZERO,
            next_ask: Duration::ZERO,
            updated: None,
            helped: Duration::ZERO,
            offer,
            download,
        })
    }

    /// Call every frame, with a clock that starts anywhere. Once it is done, this does
    /// nothing.
    pub fn update(&mut self, now: Duration) -> Result<(), SessionError> {
        match self.updated.replace(now) {
            None => self.helped = now,
            // The program was paused, so the server gets some time to answer.
            Some(last) if now.saturating_sub(last) > PAUSE => {
                self.helped = self.helped.max(now.saturating_sub(TIMEOUT - PAUSE));
            }
            Some(_) => {}
        }
        if self.is_done() {
            return Ok(());
        }
        for (message, _) in messages_from(self.transport.as_mut(), self.server)? {
            self.handle(now, message)?;
        }
        if self.is_done() {
            return Ok(());
        }
        if now.saturating_sub(self.helped) > TIMEOUT {
            let has_begun = self.download.as_ref().is_some_and(|d| d.has_begun);
            return Err(match has_begun {
                true => SessionError::Lost,
                false => SessionError::NoAnswer,
            });
        }
        let nonce = self.nonce;
        if now >= self.next_hello {
            self.next_hello = now + RESEND;
            self.send(&ToServer::Hello { nonce });
        }
        let Some(token) = self.token.filter(|_| now >= self.next_ask) else {
            return Ok(());
        };
        let Some(download) = &mut self.download else {
            self.next_ask = now + RESEND;
            self.send(&ToServer::AskOffer { nonce, token });
            return Ok(());
        };
        self.next_ask = now + MIN_GAP;
        let (id, wanted) = (download.id, download.next_pieces(now));
        for (first, wanted) in bitmaps(&wanted) {
            self.send(&ToServer::Fetch {
                nonce,
                token,
                id,
                first,
                wanted,
            });
        }
        Ok(())
    }

    /// What the server offers, once that is known. The texts in it are from a stranger.
    pub fn offer(&self) -> Option<&Option<Offer>> {
        self.offer.as_ref()
    }

    /// The next bytes of the file, in order. Call it after every update: the download
    /// waits when too much has not been taken.
    pub fn take(&mut self) -> Vec<u8> {
        let download = self.download.as_mut();
        download.map_or_else(Vec::new, |download| std::mem::take(&mut download.ready))
    }

    /// How many bytes of the file there are up to the first missing one, with those that
    /// the caller had already.
    pub fn progress(&self) -> u64 {
        self.download.as_ref().map_or(0, |d| d.progress)
    }

    /// Whether the offer is known, or the whole file has arrived. The last bytes can still
    /// be there to take.
    pub fn is_done(&self) -> bool {
        match &self.download {
            Some(download) => download.progress >= download.size,
            None => self.offer.is_some(),
        }
    }

    fn send(&mut self, message: &ToServer) {
        if let Err(error) = self.transport.send(self.server, &message.encode()) {
            tracing::debug!(%error, "a packet could not be sent");
        }
    }

    fn handle(&mut self, now: Duration, message: ToClient) -> Result<(), SessionError> {
        match message {
            ToClient::Challenge { nonce, token } if nonce == self.nonce => {
                if self.token.replace(token).is_none() {
                    self.helped = now;
                }
                self.next_hello = now + RENEW;
            }
            ToClient::Refused { nonce, reason } if nonce == self.nonce => {
                return Err(SessionError::Refused(reason));
            }
            ToClient::Offer { nonce, offer } if nonce == self.nonce => match &self.offer {
                None => self.offer = Some(offer),
                Some(ours) if self.download.is_some() && *ours != offer => {
                    return Err(SessionError::OtherOffer);
                }
                Some(_) => {}
            },
            ToClient::Piece {
                nonce,
                id,
                index,
                bytes,
            } if nonce == self.nonce => {
                if let Some(download) = &mut self.download
                    && download.id == id
                    && download.add(now, index, bytes)
                {
                    self.helped = now;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// The first piece and the bits of each [`ToServer::Fetch`] for these pieces, which are in
/// order.
fn bitmaps(mut pieces: &[u32]) -> Vec<(u32, u64)> {
    let mut found = Vec::new();
    while let Some(&first) = pieces.first() {
        let count = pieces.partition_point(|piece| piece - first < PIECES_PER_FETCH);
        let (these, rest) = pieces.split_at(count);
        let bits = these.iter().map(|piece| 1 << (piece - first));
        found.push((first, bits.fold(0, |all, bit: u64| all | bit)));
        pieces = rest;
    }
    found
}

struct Download {
    id: u64,
    size: u64,
    pieces: u32,
    /// Up to the first missing piece.
    progress: u64,
    ready: Vec<u8>,
    /// Bytes of the next piece that the caller has already.
    skip: usize,
    /// The first missing piece.
    first: u32,
    /// From `first` on, all that were asked for.
    places: VecDeque<Place>,
    has_begun: bool,
    allowance: Allowance,
    pace: Pace,
}

enum Place {
    Asked { at: Duration, is_repeated: bool },
    Lost,
    Arrived(Vec<u8>),
}

impl Download {
    fn new(offer: &Offer, from: u64) -> Self {
        let from = from.min(offer.size);
        let piece = PIECE_BYTES as u64;
        Self {
            id: offer.id(),
            size: offer.size,
            pieces: offer.pieces(),
            progress: from,
            ready: Vec::new(),
            skip: (from % piece) as usize,
            first: (from / piece) as u32,
            places: VecDeque::new(),
            has_begun: false,
            allowance: Allowance::new(PIECES, Duration::ZERO),
            pace: Pace::default(),
        }
    }

    /// Takes what a server sent. Returns whether it is a piece that was missing.
    fn add(&mut self, now: Duration, index: u32, bytes: Vec<u8>) -> bool {
        let place = index.checked_sub(self.first);
        let place = place.and_then(|place| self.places.get_mut(place as usize));
        let left = self.size - (u64::from(index) * PIECE_BYTES as u64).min(self.size);
        let Some(place) = place.filter(|_| bytes.len() as u64 == left.min(PIECE_BYTES as u64))
        else {
            return false;
        };
        let clean = match place {
            Place::Arrived(_) => return false,
            Place::Asked {
                at,
                is_repeated: false,
            } => Some(*at),
            // Nobody knows which request this answers.
            Place::Asked { .. } | Place::Lost => None,
        };
        *place = Place::Arrived(bytes);
        self.has_begun = true;
        self.pace.arrived(now, clean);
        while let Some(Place::Arrived(bytes)) = self
            .places
            .pop_front_if(|place| matches!(place, Place::Arrived(_)))
        {
            let new = &bytes[std::mem::take(&mut self.skip)..];
            self.ready.extend(new);
            self.progress += new.len() as u64;
            self.first += 1;
        }
        true
    }

    /// The pieces to ask for now, in order: first those that were lost.
    fn next_pieces(&mut self, now: Duration) -> Vec<u32> {
        let mut under_way = 0;
        for place in &mut self.places {
            if let Place::Asked { at, .. } = *place {
                match self.pace.is_lost(now, at) {
                    true => *place = Place::Lost,
                    false => under_way += 1,
                }
            }
        }
        self.allowance.fill(PIECES, now);
        let room = (self.pace.window as usize).saturating_sub(under_way);
        let room = room.min(self.allowance.left() as usize);
        let lost = self.places.iter_mut().zip(self.first..);
        let lost = lost.filter(|(place, _)| matches!(place, Place::Lost));
        let mut pieces = Vec::new();
        for (place, index) in lost.take(room) {
            *place = Place::Asked {
                at: now,
                is_repeated: true,
            };
            pieces.push(index);
        }
        let waiting = self.ready.len().div_ceil(PIECE_BYTES);
        while pieces.len() < room && self.places.len() + waiting < MAX_AHEAD {
            let index = self.first + self.places.len() as u32;
            if index >= self.pieces {
                break;
            }
            self.places.push_back(Place::Asked {
                at: now,
                is_repeated: false,
            });
            pieces.push(index);
        }
        self.pace.under_way = under_way + pieces.len();
        self.allowance.spend(pieces.len() as f32);
        pieces
    }
}

/// How many pieces to have under way, and when one is lost.
struct Pace {
    window: f32,
    /// Below this, the window doubles with every round trip.
    fast_until: f32,
    /// At the last look.
    under_way: usize,
    /// The average round trip and how far others are from it, once one is known.
    trip: Option<(Duration, Duration)>,
    /// Doubles each time that nothing came for so long.
    patience: Duration,
    /// When the latest was asked for of those that arrived.
    newest: Duration,
    /// Losses of what was asked for before are no news.
    halved: Duration,
    /// All that was asked for before is lost.
    given_up: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            window: *WINDOW.start(),
            fast_until: *WINDOW.end(),
            under_way: 0,
            trip: None,
            patience: FIRST_PATIENCE,
            newest: Duration::ZERO,
            halved: Duration::ZERO,
            given_up: Duration::ZERO,
        }
    }
}

impl Pace {
    /// A piece came. `asked` is when it was asked for, if that is certain.
    fn arrived(&mut self, now: Duration, asked: Option<Duration>) {
        // A larger window would mean nothing while something else holds up the pieces.
        if self.under_way as f32 >= self.window / 2.0 {
            let growth = match self.window < self.fast_until {
                true => 1.0,
                false => 1.0 / self.window,
            };
            self.window = (self.window + growth).min(*WINDOW.end());
        }
        let Some(asked) = asked else { return };
        self.newest = self.newest.max(asked);
        // As TCP does it, in RFC 6298.
        let trip = now.saturating_sub(asked);
        let (average, spread) = match self.trip {
            None => (trip, trip / 2),
            Some((average, spread)) => (
                (average * 7 + trip) / 8,
                (spread * 3 + average.abs_diff(trip)) / 4,
            ),
        };
        self.trip = Some((average, spread));
        self.patience = (average + spread * 4).clamp(*PATIENCE.start(), *PATIENCE.end());
    }

    /// Whether a piece that was asked for at this time is not going to come. This slows
    /// down the rest.
    fn is_lost(&mut self, now: Duration, asked: Duration) -> bool {
        // Others came that were asked for clearly later.
        let trip = self.trip.map_or(FIRST_PATIENCE, |(average, _)| average);
        let is_overtaken = asked + trip / 4 < self.newest;
        let is_late = now.saturating_sub(asked) > self.patience;
        if !is_overtaken && !is_late {
            return asked < self.given_up;
        }
        if asked >= self.halved {
            self.halved = now;
            self.window = (self.window / 2.0).max(*WINDOW.start());
            self.fast_until = self.window;
            if is_late {
                // Whoever waits for each of the others would only lose time.
                self.given_up = now;
                self.patience = (self.patience * 2).min(*PATIENCE.end());
            }
        }
        true
    }
}
