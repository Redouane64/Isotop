// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Goes on with another map, for the same players.

use crate::{Config, Server, SetupError};
use game_shared::protocol::Farewell;
use net_api::Transport;
use std::collections::BTreeMap;
use std::io;
use std::mem::{swap, take};
use std::net::SocketAddr;
use world::Value;

/// What a server has until it gets the transport of the one before.
struct Nowhere;

impl Transport for Nowhere {
    fn send(&mut self, _: SocketAddr, _: &[u8]) -> io::Result<()> {
        Ok(())
    }

    fn receive(&mut self, _: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        Ok(None)
    }

    fn address(&self) -> io::Result<SocketAddr> {
        Err(io::ErrorKind::NotConnected.into())
    }
}

impl Server {
    /// Tells everyone that another map comes, and begins with it. They can join again at
    /// once. If this fails, the game goes on as if nothing had happened.
    ///
    /// Everything that is not about the map stays: who can join, the name, what
    /// [`introduce`](Self::introduce) says, bans, mutes,
    /// numbers and names of players with the texts that wait for them, cheats, the download, orders, rules, the limits with what is used up of them, and what
    /// the game keeps with [`World::keep`](world::World::keep). What players held does not.
    ///
    /// The rest is as in a new server, so call these again if you did at the start:
    /// [`hide_unseen`](Self::hide_unseen), [`follow_player`](Self::follow_player) or
    /// [`set_player_body`](Self::set_player_body),
    /// [`set_item_scripts`](Self::set_item_scripts), [`let_fall`](Self::let_fall) and
    /// [`set_actions`](Self::set_actions).
    pub fn change_map(
        &mut self,
        physics: physics_api::Backend,
        config: Config,
    ) -> Result<(), SetupError> {
        self.change_map_keeping(physics, config, None)
    }

    /// The same, but these values go along instead of what the game keeps now, if there are
    /// any. They can be from when a script asked for the map.
    pub fn change_map_keeping(
        &mut self,
        physics: physics_api::Backend,
        config: Config,
        kept: Option<BTreeMap<String, Value>>,
    ) -> Result<(), SetupError> {
        let mut next = Self::new(Box::new(Nowhere), physics, config)?;
        if self.has_said {
            // The logic of this map still passes it on, to those for whom it was written.
            self.run_tick();
            self.finish_tick();
        }
        for (name, value) in kept.as_ref().unwrap_or(self.world.kept()) {
            if let Err(error) = next.keep(name, value.clone()) {
                tracing::warn!(name, %error, "a value is not kept on the next map");
            }
        }
        for (name, value) in self.world.rules() {
            // They were all right on this map.
            let _ = next.set_rule(name, Some(value.clone()));
        }
        let present = self.present();
        let mut mutes = take(&mut self.moderation.mutes);
        mutes.map_changes(&present, |address| self.gone.expects(address, self.now));
        let mut left = take(&mut self.left);
        for index in 0..self.players.len() {
            if let Some(player) = self.dismiss(index, Farewell::NextMap) {
                self.gone.add(player.address, player.session, self.now);
                self.keep_luggage(player);
            }
        }
        // Their ids mean others there.
        left.iter_mut().for_each(|gone| gone.id = None);
        next.left = left;
        next.numbered = self.numbered;
        // Only now, because whoever leaves for good forgets theirs.
        self.moderation.mutes = mutes;
        swap(&mut next.gone, &mut self.gone);
        swap(&mut next.luggage, &mut self.luggage);
        swap(&mut next.transport, &mut self.transport);
        swap(&mut next.name, &mut self.name);
        swap(&mut next.secret, &mut self.secret);
        swap(&mut next.greetings, &mut self.greetings);
        swap(&mut next.joins, &mut self.joins);
        swap(&mut next.moderation, &mut self.moderation);
        swap(&mut next.introduction, &mut self.introduction);
        swap(&mut next.orders, &mut self.orders);
        swap(&mut next.downloads, &mut self.downloads);
        swap(&mut next.wave, &mut self.wave);
        next.allow_cheats(self.allows_cheats);
        next.malformed = self.malformed;
        next.flood_until = self.flood_until;
        next.now = self.now;
        *self = next;
        Ok(())
    }
}
