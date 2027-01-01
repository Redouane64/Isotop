// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Those who were sent on to the next map, and may not have heard of it.

use crate::abuse::Dropped;
use crate::{INPUTS, TIMEOUT};
use game_shared::protocol::MAX_PLAYERS;
use net_api::limit::{Allowance, Rate};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::Duration;

/// Goodbyes to one player.
const GOODBYES: Rate = Rate {
    burst: 1.0,
    per_second: 4.0,
};

struct Gone {
    address: SocketAddr,
    session: u64,
    since: Duration,
    inputs: Allowance,
    goodbyes: Allowance,
}

/// Oldest first, and never more than [`MAX_PLAYERS`].
#[derive(Default)]
pub struct AllGone(VecDeque<Gone>);

impl AllGone {
    pub fn add(&mut self, address: SocketAddr, session: u64, now: Duration) {
        if self.0.len() == MAX_PLAYERS {
            self.0.pop_front();
        }
        self.0.push_back(Gone {
            address,
            session,
            since: now,
            inputs: Allowance::new(INPUTS, now),
            goodbyes: Allowance::new(GOODBYES, now),
        });
    }

    /// They have joined again.
    pub fn forget(&mut self, address: SocketAddr) {
        self.0.retain(|gone| gone.address != address);
    }

    /// Whether someone may still be on the way to this map.
    pub fn expects(&self, address: SocketAddr, now: Duration) -> bool {
        let mut all = self.0.iter();
        all.any(|gone| gone.address == address && now.saturating_sub(gone.since) <= TIMEOUT)
    }

    /// After a packet of a session that no player has: whether to say goodbye again.
    pub fn hear(
        &mut self,
        address: SocketAddr,
        session: u64,
        now: Duration,
    ) -> Result<bool, Dropped> {
        let is_old = |gone: &mut Gone| now.saturating_sub(gone.since) > TIMEOUT;
        while self.0.pop_front_if(is_old).is_some() {}
        let mut all = self.0.iter_mut();
        let gone = all.find(|gone| gone.address == address && gone.session == session);
        let gone = gone.ok_or(Dropped::Unknown)?;
        match gone.inputs.take(INPUTS, now) {
            true => Ok(gone.goodbyes.take(GOODBYES, now)),
            false => Err(Dropped::Excessive),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_maps_in_a_row_keep_only_the_newest() {
        let address = |port| SocketAddr::from(([192, 0, 2, 1], port));
        let mut all = AllGone::default();
        let count = 3 * MAX_PLAYERS as u16;
        for i in 0..count {
            all.add(address(i), i.into(), Duration::ZERO);
        }
        assert_eq!(all.0.len(), MAX_PLAYERS);
        let mut knows = |i: u16| all.hear(address(i), i.into(), Duration::ZERO).is_ok();
        assert!(knows(count - 1) && knows(count - MAX_PLAYERS as u16));
        assert!(!knows(count - MAX_PLAYERS as u16 - 1));
    }
}
