// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How good the connection of each player is, for whoever runs the server and for the
//! player.

use crate::abuse::Dropped;
use crate::{Player, Server};
use game_shared::health::{Health, Losses, Meter, SECONDS, Types};
use game_shared::protocol::{ToClient, ToServer};
use net_api::limit::{Allowance, Rate};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

/// Reports of one player. A real client sends one per second, but they can come in bunches.
const REPORTS: Rate = Rate {
    burst: 10.0,
    per_second: 2.0,
};

/// What only the player's end can know. It can say anything: this is only for showing it.
#[derive(Default)]
pub struct Report {
    /// How many packets the player had sent.
    pub sent: u32,
    /// In percent.
    pub lost: Option<u8>,
    /// In the last [`SECONDS`].
    pub corrections: u16,
    /// In metres.
    pub farthest: f32,
}

/// Measures all packets with the session of one player. The welcome is not one of them,
/// because it only tells the player the session.
pub struct Connection {
    pub meter: Meter,
    losses: Losses,
    /// Packets to the player.
    sent: u32,
    /// The newest one.
    report: Report,
    reports: Allowance,
}

impl Connection {
    pub fn new(types: Arc<Types>, now: Duration) -> Self {
        Self {
            meter: Meter::new(types, now),
            losses: Losses::default(),
            sent: 0,
            report: Report::default(),
            reports: Allowance::new(REPORTS, now),
        }
    }

    /// The report itself has already been counted as a packet.
    pub fn take_report(&mut self, report: Report, now: Duration) -> Result<(), Dropped> {
        if !self.reports.take(REPORTS, now) {
            return Err(Dropped::Excessive);
        }
        if report.sent > self.report.sent {
            self.losses.report(report.sent);
            self.report = report;
        }
        Ok(())
    }

    /// What got lost on the way from the player, as in `ToClient::Delays`.
    fn lost(&self) -> Option<u8> {
        let share = self.losses.share()?;
        Some((share * 100.0).round() as u8)
    }
}

impl Player {
    /// Counts a packet to this player that leaves now. Returns where to, and its bytes.
    pub(crate) fn pack(&mut self, mut message: ToClient) -> (SocketAddr, Vec<u8>) {
        let connection = &mut self.connection;
        connection.sent = connection.sent.wrapping_add(1);
        // Only now is it known how many were before it.
        if let ToClient::Delays { sent, lost, .. } = &mut message {
            (*sent, *lost) = (connection.sent, connection.lost());
        }
        let packet = message.encode();
        connection.meter.to_player(&message, packet.len());
        (self.address, packet)
    }

    pub(crate) fn health(&self) -> Health {
        let Connection {
            meter,
            losses,
            report,
            ..
        } = &self.connection;
        Health {
            delay: self.delay.get(),
            lost_to_player: report.lost.map(|percent| f32::from(percent) / 100.0),
            lost_from_player: losses.share(),
            corrections: f32::from(report.corrections) / SECONDS as f32,
            farthest: report.farthest,
            ..meter.get()
        }
    }
}

impl Server {
    /// Counts a packet of a player, whatever becomes of it: it did arrive.
    pub(crate) fn count_arrived(&mut self, from: SocketAddr, message: &ToServer, size: usize) {
        let session = match message {
            ToServer::Input { session, .. }
            | ToServer::Cheat { session, .. }
            | ToServer::Talk { session, .. }
            | ToServer::Report { session, .. }
            | ToServer::Show { session, .. }
            | ToServer::Bye { session } => *session,
            _ => return,
        };
        let index = self.find(from, session).ok();
        if let Some(player) = index.and_then(|index| self.players[index].as_mut()) {
            player.connection.losses.count();
            player.connection.meter.from_player(size);
        }
    }
}
