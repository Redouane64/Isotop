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
    maps: Vec<String>,
    /// Where in `maps` the present one is. A map can be there more than once.
    place: Option<usize>,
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
        let place = place_after(&maps, None, server.map().0);
        Self {
            name,
            maps,
            place,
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
        self.place = place_after(&self.maps, self.place, name);
        self.failed.clear();
        tracing::info!(map = name, took = ?start.elapsed(), "changed the map");
        Ok(())
    }

    /// Those to play one after another, and the place of the present one.
    pub fn maps(&self) -> (&[String], Option<usize>) {
        (&self.maps, self.place)
    }

    /// The first one follows after the last, and after one that is not in the list.
    pub fn next_map(&self) -> Option<&String> {
        let next = self.place.and_then(|place| self.maps.get(place + 1));
        next.or(self.maps.first())
    }

    /// The server ends a moment later.
    pub fn stop(&mut self) {
        self.stops.get_or_insert(Instant::now() + LAST_WORDS);
    }

    pub fn has_stopped(&self) -> bool {
        self.stops.is_some_and(|stops| stops <= Instant::now())
    }
}

/// Where this map comes next in the list, which goes round.
fn place_after(maps: &[String], place: Option<usize>, name: &str) -> Option<usize> {
    let first = place.map_or(0, |place| place + 1);
    let mut places = (first..maps.len()).chain(0..first);
    places.find(|&place| maps.get(place).is_some_and(|map| map == name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_can_be_in_the_list_more_than_once() {
        let maps = ["a", "b", "a", "c"].map(String::from);
        let place = |before, name| place_after(&maps, before, name);
        assert_eq!(place(None, "a"), Some(0));
        assert_eq!(place(Some(1), "a"), Some(2));
        assert_eq!(place(Some(2), "c"), Some(3));
        assert_eq!(place(Some(3), "a"), Some(0));
        assert_eq!(place(Some(3), "c"), Some(3));
        assert_eq!(place(Some(3), "d"), None);
        assert_eq!(place_after(&[], None, "a"), None);
    }
}
