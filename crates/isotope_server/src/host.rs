// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The running server and everything that belongs to it, for the commands.

use crate::bans::Bans;
use crate::stage::Stage;
use content::LiveScripts;
use game_server::Server;
use std::collections::BTreeSet;
use std::error::Error;
use std::time::{Duration, Instant};
use world::Ask;

/// How long the server goes on after it is told to stop, so that whoever told it from
/// elsewhere gets the answer, also if it is lost at first.
const LAST_WORDS: Duration = Duration::from_millis(500);
/// Maps that could not be loaded. A game that asks for more gets no others.
const MAX_FAILED: usize = 64;

pub struct Host {
    pub name: String,
    /// Those to play one after another.
    pub maps: Vec<String>,
    pub server: Server,
    pub bans: Bans,
    pub stage: Stage,
    scripts: Option<LiveScripts>,
    started: Instant,
    stops: Option<Instant>,
    /// What scripts on this map asked for in vain.
    failed: BTreeSet<String>,
    has_warned: bool,
}

impl Host {
    pub fn new(
        name: String,
        maps: Vec<String>,
        stage: Stage,
        (server, scripts): (Server, Option<LiveScripts>),
        bans: Bans,
    ) -> Self {
        Self {
            name,
            maps,
            server,
            bans,
            stage,
            scripts,
            started: Instant::now(),
            stops: None,
            failed: BTreeSet::new(),
            has_warned: false,
        }
    }

    /// How long it runs.
    pub fn age(&self) -> Duration {
        self.started.elapsed()
    }

    /// Goes on with the game. Returns how long to wait before the next call.
    pub fn update(&mut self) -> Duration {
        if let Some(scripts) = &mut self.scripts
            && let Some(changed) = scripts.changed()
        {
            self.server.change_entity_types(changed.types);
            scripts.log_mistakes(self.server.reload_item_scripts(changed.items));
        }
        let wait = self.server.update(self.age());
        for ask in self.server.take_asks() {
            let Ask::ChangeMap { map, .. } = ask else {
                if !std::mem::replace(&mut self.has_warned, true) {
                    tracing::warn!("this server can't save or load games, as a script wants");
                }
                continue;
            };
            // A script can ask again at every tick.
            if self.failed.contains(&map) || self.failed.len() >= MAX_FAILED {
                continue;
            }
            match self.change_map(&map) {
                // What else the scripts of the last map wanted is over.
                Ok(()) => break,
                Err(error) => {
                    let error = project::explain(&*error);
                    tracing::warn!(map, error, "can't change the map, as a script wants");
                    self.failed.insert(map);
                }
            }
        }
        wait
    }

    /// Goes on with another map, or with this one from its start. Nobody can play while it
    /// loads. If it fails, the game goes on as it was.
    pub fn change_map(&mut self, name: &str) -> Result<(), Box<dyn Error>> {
        let start = Instant::now();
        let scene = self.stage.load(name)?;
        self.scripts = self.stage.change(&mut self.server, scene)?;
        self.failed.clear();
        tracing::info!(map = name, took = ?start.elapsed(), "changed the map");
        Ok(())
    }

    /// The server ends a moment later.
    pub fn stop(&mut self) {
        self.stops.get_or_insert(Instant::now() + LAST_WORDS);
    }

    pub fn has_stopped(&self) -> bool {
        self.stops.is_some_and(|stops| stops <= Instant::now())
    }
}
