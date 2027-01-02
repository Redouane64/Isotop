// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Measures how good the connection to the server is, and tells the server.

use game_shared::health::{Health, LEAST_CORRECTION, Losses, Meter, SECONDS, Types};
use game_shared::protocol::{ToClient, ToServer};
use map_api::MAX_COORDINATE;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

/// How many seconds are remembered for the graph of the network view.
pub const SHOWN: usize = 60;
const SECOND: Duration = Duration::from_secs(1);

/// What a second was like, for the graph.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Second {
    /// `None` if it was not known, or if nothing arrived.
    pub delay: Option<Duration>,
    /// On the way to the player.
    pub has_losses: bool,
    pub has_corrections: bool,
    /// Nothing arrived.
    pub is_silent: bool,
}

/// The connection of one session.
pub struct Connection {
    meter: Meter,
    losses: Losses,
    /// Packets with this session, in both directions.
    sent: u32,
    arrived: u32,
    /// What the server had sent at its last report, and what had arrived.
    reported: (u32, u32),
    /// The tick of that report.
    tick: u32,
    /// What the server said about the packets from this player.
    lost_from_player: Option<f32>,
    next_report: Duration,
    /// What had arrived when the present second began.
    before: u32,
    present: Second,
    /// Those before it, oldest first.
    past: VecDeque<Second>,
}

impl Connection {
    /// Call it for the `Welcome`, which neither end counts.
    pub fn new(types: Types, now: Duration) -> Self {
        Self {
            meter: Meter::new(Arc::new(types), now),
            losses: Losses::default(),
            sent: 0,
            arrived: 0,
            reported: (0, 0),
            tick: 0,
            lost_from_player: None,
            next_report: now + SECOND,
            before: 0,
            present: Second::default(),
            past: VecDeque::new(),
        }
    }

    /// Call it every frame, before what arrived.
    pub fn update(&mut self, now: Duration) {
        self.meter.update(now);
    }

    /// A packet of this session.
    pub fn arrived(&mut self, message: &ToClient, size: usize) {
        self.meter.to_player(message, size);
        self.losses.count();
        self.arrived = self.arrived.wrapping_add(1);
        if let ToClient::Delays {
            tick, sent, lost, ..
        } = message
        {
            self.report(*tick, *sent, *lost);
        }
    }

    fn report(&mut self, tick: u32, sent: u32, lost: Option<u8>) {
        // An older one was overtaken. 0 can't be true, because the report counts too.
        if tick <= self.tick || sent == 0 {
            return;
        }
        self.tick = tick;
        self.losses.report(sent);
        self.lost_from_player = lost.map(|percent| f32::from(percent) / 100.0);
        let more = sent.wrapping_sub(self.reported.0);
        // As in `Losses`, the first one is only to compare the next with.
        self.present.has_losses |=
            self.reported.0 != 0 && more > self.arrived.wrapping_sub(self.reported.1);
        self.reported = (sent, self.arrived);
    }

    pub fn sent(&mut self, size: usize) {
        self.meter.from_player(size);
        self.sent = self.sent.wrapping_add(1);
    }

    /// The server put the player this far from where the game had them, without a reason
    /// that the client knows.
    pub fn corrected(&mut self, metres: f32) {
        // A server can say nonsense, and no packet can hold all of it.
        self.meter.corrected(metres.min(MAX_COORDINATE));
        self.present.has_corrections |= metres >= LEAST_CORRECTION;
    }

    /// Once a second, what the server should know. Send it at once, because it says how many
    /// packets there are with it.
    pub fn next_report(
        &mut self,
        now: Duration,
        session: u64,
        delay: Option<Duration>,
    ) -> Option<ToServer> {
        if now < self.next_report {
            return None;
        }
        // Not sooner after a long frame, or a part of a second would count as a whole one.
        self.next_report = now + SECOND;
        let is_silent = self.arrived == self.before;
        self.before = self.arrived;
        if self.past.len() == SHOWN {
            self.past.pop_front();
        }
        let present = std::mem::take(&mut self.present);
        self.past.push_back(Second {
            delay: delay.filter(|_| !is_silent),
            has_losses: present.has_losses || is_silent,
            is_silent,
            ..present
        });
        let health = self.meter.get();
        let share = self.losses.share();
        Some(ToServer::Report {
            session,
            sent: self.sent.wrapping_add(1),
            lost: share.map(|share| (share * 100.0).round() as u8),
            corrections: (health.corrections * SECONDS as f32).round() as u16,
            farthest: health.farthest,
        })
    }

    pub fn health(&self, delay: Option<Duration>) -> Health {
        Health {
            delay,
            lost_to_player: self.losses.share(),
            lost_from_player: self.lost_from_player,
            ..self.meter.get()
        }
    }

    /// The last ones, oldest first.
    pub fn seconds(&self) -> impl Iterator<Item = Second> {
        self.past.iter().copied()
    }
}

/// Which session a packet belongs to. `None` for those that come before one, and for
/// `Welcome`.
pub fn session_of(message: &ToClient) -> Option<u64> {
    match message {
        ToClient::Snapshot { session, .. }
        | ToClient::Sounds { session, .. }
        | ToClient::Steps { session, .. }
        | ToClient::Effects { session, .. }
        | ToClient::Texts { session, .. }
        | ToClient::Items { session, .. }
        | ToClient::Music { session, .. }
        | ToClient::Flights { session, .. }
        | ToClient::Bursts { session, .. }
        | ToClient::Marks { session, .. }
        | ToClient::CheatAnswer { session, .. }
        | ToClient::Talked { session, .. }
        | ToClient::Rows { session, .. }
        | ToClient::Delays { session, .. }
        | ToClient::Lamps { session, .. }
        | ToClient::Strengths { session, .. }
        | ToClient::Lights { session, .. }
        | ToClient::Ongoing { session, .. }
        | ToClient::SoundAreas { session, .. }
        | ToClient::Bodies { session, .. }
        | ToClient::Shapes { session, .. }
        | ToClient::Bye { session, .. } => Some(*session),
        ToClient::Welcome { .. }
        | ToClient::Challenge { .. }
        | ToClient::Refused { .. }
        | ToClient::Offer { .. }
        | ToClient::Piece { .. }
        | ToClient::Administered { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delays(tick: u32, sent: u32) -> ToClient {
        ToClient::Delays {
            session: 1,
            tick,
            delays: Vec::new(),
            sent,
            lost: Some(3),
        }
    }

    /// The second that ends at this time.
    fn end(connection: &mut Connection, seconds: u64) -> Second {
        let delay = Some(Duration::from_millis(40));
        let now = SECOND * seconds as u32;
        assert!(connection.next_report(now, 1, delay).is_some());
        assert!(connection.next_report(now, 1, delay).is_none());
        connection.seconds().last().unwrap()
    }

    #[test]
    fn each_second_says_what_happened_in_it() {
        let mut connection = Connection::new(Types::default(), Duration::ZERO);
        connection.arrived(&delays(1, 1), 20);
        let good = Second {
            delay: Some(Duration::from_millis(40)),
            ..Second::default()
        };
        assert_eq!(end(&mut connection, 1), good);
        // Two more were sent, but only the report arrived.
        connection.arrived(&delays(2, 3), 20);
        connection.corrected(0.5);
        let bad = Second {
            has_losses: true,
            has_corrections: true,
            ..good
        };
        assert_eq!(end(&mut connection, 2), bad);
        assert_eq!(connection.health(None).lost_to_player, Some(0.5));
        assert_eq!(connection.health(None).lost_from_player, Some(0.03));
        let silent = Second {
            delay: None,
            has_losses: true,
            has_corrections: false,
            is_silent: true,
        };
        assert_eq!(end(&mut connection, 3), silent);
        for second in 4..200 {
            end(&mut connection, second);
        }
        assert_eq!(connection.seconds().count(), SHOWN);
    }

    #[test]
    fn a_server_that_does_not_count_says_nothing_about_losses() {
        let mut connection = Connection::new(Types::default(), Duration::ZERO);
        connection.arrived(&delays(1, 0), 20);
        assert!(!end(&mut connection, 1).has_losses);
        let health = connection.health(None);
        assert_eq!(
            (health.lost_to_player, health.lost_from_player),
            (None, None)
        );
    }
}
