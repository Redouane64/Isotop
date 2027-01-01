// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What belongs to players who were sent on to the next map, until they join there: their
//! number and name, the texts that wait for them, and up to where the server took theirs.

use crate::talk::{Gone, Talk};
use crate::{Player, Server};
use game_shared::protocol::MAX_PLAYERS;
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::Duration;
use world::PlayerName;

/// A player can take as long as `TIMEOUT` to notice that the map has changed, and as long
/// again to join.
const KEPT: Duration = Duration::from_secs(30);
/// Under which one player can claim the same.
const MAX_SESSIONS: usize = 4;

pub struct Luggage {
    pub owner: Gone,
    /// The name that they asked for.
    pub wanted: Option<PlayerName>,
    pub talk: Talk,
    /// Any of these, together with the address, proves whose it is. There are several if the
    /// map changed again before the server knew whether they got the last one.
    pub sessions: Vec<u64>,
    since: Duration,
}

/// Oldest first, and never more than [`MAX_PLAYERS`].
#[derive(Default)]
pub struct AllLuggage(VecDeque<Luggage>);

impl AllLuggage {
    fn add(&mut self, luggage: Luggage) {
        if self.0.len() == MAX_PLAYERS {
            self.0.pop_front();
        }
        self.0.push_back(luggage);
    }

    /// Only once, and only for its owner.
    pub fn claim(&mut self, address: SocketAddr, session: u64) -> Option<Luggage> {
        let is_theirs = |luggage: &Luggage| {
            luggage.owner.who.address == address && luggage.sessions.contains(&session)
        };
        let place = self.0.iter().position(is_theirs)?;
        self.0.remove(place)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Luggage> {
        self.0.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Luggage> {
        self.0.iter_mut()
    }
}

impl Player {
    /// What to keep of them. `numbered` is how many numbers there are.
    fn pack_up(self, numbered: u32, now: Duration) -> Luggage {
        let who = self.someone();
        let mut sessions = match self.playing {
            // They know this one, and use no older one any more.
            true => Vec::new(),
            false => self.claimed,
        };
        if sessions.len() == MAX_SESSIONS {
            // The first is the last that they have surely heard of.
            sessions.remove(1);
        }
        sessions.push(self.session);
        Luggage {
            owner: Gone {
                who,
                id: None,
                name: self.name,
                numbered,
            },
            wanted: self.wanted,
            talk: self.talk,
            sessions,
            since: now,
        }
    }
}

impl Server {
    /// Keeps what belongs to a player who is no longer in the game, but comes back.
    pub(crate) fn keep_luggage(&mut self, player: Player) {
        self.luggage.add(player.pack_up(self.numbered, self.now));
    }

    /// Forgets the texts of those who did not come back, but not yet who they were.
    pub(crate) fn drop_old_luggage(&mut self) {
        let now = self.now;
        let is_old = |luggage: &mut Luggage| now.saturating_sub(luggage.since) > KEPT;
        while let Some(Luggage { owner, .. }) = self.luggage.0.pop_front_if(is_old) {
            self.remember(owner);
        }
    }
}
