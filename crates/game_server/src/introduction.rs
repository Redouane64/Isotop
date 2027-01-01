// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What people who look for a server learn about this one without joining.

use crate::Server;
use game_shared::about::About;
use game_shared::protocol::VERSION;

/// This stays when the map changes.
#[derive(Default)]
pub(crate) struct Introduction {
    /// `None` while the server tells nothing.
    game: Option<String>,
    /// As the transport has it.
    told: Vec<u8>,
}

impl Server {
    /// From the next update on, tells whoever asks that this is a server of this game, with
    /// its name, its map, how many play, and whether it has a password. `None`, as at the
    /// start, tells nothing. Only the transport of a [`net_api::Secure::host`] does this.
    pub fn introduce(&mut self, game: Option<String>) {
        self.introduction.game = game;
    }

    /// Before questions are answered, so that the answers are right.
    pub(crate) fn update_introduction(&mut self) {
        let game = self.introduction.game.as_ref();
        let about = game.map(|game| About {
            version: VERSION,
            game: game.clone(),
            name: self.name.clone(),
            map: self.map_name.clone(),
            players: self.player_count() as u8,
            places: self.players.len() as u8,
            has_password: self.moderation.has_password(),
        });
        let about = about.map(|about| about.encode()).unwrap_or_default();
        if about != self.introduction.told {
            self.transport.tell_about(&about);
            self.introduction.told = about;
        }
    }
}
