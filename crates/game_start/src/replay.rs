// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays recorded games again, in a window or without one.

use crate::{ANY_LOCAL, Games, Hosted, OwnServer, actions, found, serve};
use content::Maps;
use game_client::session::Contact;
use game_client::{Client, Companion, Replayed, Seen};
use game_server::Progress;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use net_api::LocalNetwork;
use recordings::Recording;
use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;
use std::time::Duration;

/// The server of a replay, for the client that shows it.
struct Running(OwnServer);

impl Replayed for Running {
    fn progress(&self) -> Seen {
        let server = self.0.borrow();
        let none = Progress::default();
        let progress = server.progress().unwrap_or(&none);
        let time = |ticks: u32| Duration::from_secs(ticks.into()) / TICKS_PER_SECOND;
        Seen {
            played: time(progress.tick),
            length: time(progress.ticks),
            differs_from: progress.difference.map(|difference| time(difference.tick)),
        }
    }

    fn watch_from(&self, place: Vec3) {
        self.0.borrow_mut().watch_from(place);
    }
}

impl Games {
    /// Shows a recorded game. The player looks at it from wherever they want.
    pub fn replay(&self, client: &mut Client, recording: Recording) -> Result<(), Box<dyn Error>> {
        let LocalNetwork(network) = found(&self.local)?;
        let header = recording.header.clone();
        for doubt in doubts(&self.maps, &recording) {
            tracing::warn!("the game may not go on as it did: {doubt}");
        }
        let game = Hosted {
            map: Some(&header.map),
            place: None,
            max_players: header.max_players.into(),
        };
        let backends = (self.physics, self.rigid);
        let loaded = (self.map_format, backends, client.assets());
        let own = (self.entity_types.clone(), &self.languages);
        // Changes of the scripts would change the game.
        let (mut server, address, _) =
            serve(own, network.as_ref(), &self.maps, None, loaded, game)?;
        server.replay(recording)?;
        let server = Rc::new(RefCell::new(server));
        let running = Rc::clone(&server);
        let companion: Companion = Box::new(move |now| {
            let mut server = running.borrow_mut();
            server.update(now);
            server.next_tick()
        });
        let transport = network.open(ANY_LOCAL)?;
        self.enter(
            client,
            Contact::new(transport, address),
            String::new(),
            Some(companion),
        )?;
        client.watch(Box::new(Running(server)));
        Ok(())
    }
}

/// Why the game may go another way with these maps and on this computer.
pub fn doubts(maps: &Maps, recording: &Recording) -> Vec<String> {
    let actions = actions(maps, &recording.header.map);
    game_server::doubts(&recording.header, maps.rules_checksum(&actions))
}
