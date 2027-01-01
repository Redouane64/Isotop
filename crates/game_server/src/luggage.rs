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
/// For those who leave again before they play there, because they have to download the map.
const KEPT_FOR_DOWNLOAD: Duration = Duration::from_secs(10 * 60);
/// Under which one player can claim the same.
const MAX_SESSIONS: usize = 4;

pub struct Luggage {
    pub owner: Gone,
    /// The name that they asked for.
    pub wanted: Option<PlayerName>,
    pub talk: Talk,
    /// Any of these, from a computer with the same address, proves whose it is. There are
    /// several if the map changed again before the server knew whether they got the last one.
    pub sessions: Vec<u64>,
    until: Duration,
}

/// Oldest first, and never more than [`MAX_PLAYERS`].
#[derive(Default)]
pub struct AllLuggage(VecDeque<Luggage>);

impl AllLuggage {
    /// Only once, and only for its owner. After a download, they come from another port.
    pub fn claim(&mut self, address: SocketAddr, session: u64) -> Option<Luggage> {
        let is_theirs = |luggage: &Luggage| {
            luggage.owner.who.address.ip() == address.ip() && luggage.sessions.contains(&session)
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
    /// They claimed what is theirs, and nobody knows whether they have heard of it.
    pub(crate) fn has_unopened_luggage(&self) -> bool {
        !self.playing && !self.claimed.is_empty()
    }

    /// What to keep of them. `numbered` is how many numbers there are.
    fn pack_up(&self, numbered: u32, until: Duration) -> Luggage {
        let who = self.someone();
        let mut sessions = match self.playing {
            // They know this one, and use no older one any more.
            true => Vec::new(),
            false => self.claimed.clone(),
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
                name: self.name.clone(),
                numbered,
            },
            wanted: self.wanted.clone(),
            talk: self.talk.clone(),
            sessions,
            until,
        }
    }
}

impl Server {
    /// Keeps what belongs to a player who is no longer in the game, but comes back.
    pub(crate) fn keep_luggage(&mut self, player: &Player) {
        let time = match player.has_unopened_luggage() {
            true => KEPT_FOR_DOWNLOAD,
            false => KEPT,
        };
        if self.luggage.0.len() == MAX_PLAYERS {
            self.drop_luggage(0);
        }
        let luggage = player.pack_up(self.numbered, self.now + time);
        self.luggage.0.push_back(luggage);
    }

    /// Lets the players of another server of this program go on here as the same ones, with
    /// the texts that wait for them. Both servers need the same clock, and this one must be
    /// new.
    pub fn expect_players_of(&mut self, before: &Self) {
        self.numbered = before.numbered;
        for player in before.players.iter().flatten() {
            let luggage = player.pack_up(before.numbered, before.now + KEPT);
            self.luggage.0.push_back(luggage);
        }
    }

    /// Forgets the texts of those who did not come back, but not yet who they were.
    pub(crate) fn drop_old_luggage(&mut self) {
        let now = self.now;
        let is_old = |luggage: &Luggage| now > luggage.until;
        while let Some(place) = self.luggage.0.iter().position(is_old) {
            self.drop_luggage(place);
        }
    }

    fn drop_luggage(&mut self, place: usize) {
        if let Some(Luggage { owner, .. }) = self.luggage.0.remove(place) {
            self.forget_mutes_by(owner.who.address);
            self.remember(owner);
        }
    }

    /// After someone with this address left for good. Someone else with it can still play or
    /// be on the way to this map, such as the real player after an old request of theirs.
    pub(crate) fn forget_mutes_by(&mut self, address: SocketAddr) {
        if !self.present().iter().any(|who| who.address == address) {
            self.moderation.mutes.left(address);
        }
    }
}
