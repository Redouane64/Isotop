// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The running server and everything that belongs to it, for the commands.

use crate::bans::Bans;
use crate::stage::Stage;
use content::LiveScripts;
use game_server::Server;
use std::collections::{BTreeSet, VecDeque};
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
    wanted: Wanted,
}

/// What scripts asked for.
#[derive(Default)]
struct Wanted {
    /// Each once, in their order.
    maps: VecDeque<String>,
    has_warned: bool,
}

impl Wanted {
    fn hear(&mut self, asks: Vec<Ask>) {
        for ask in asks {
            let Ask::ChangeMap { map, .. } = ask else {
                if !std::mem::replace(&mut self.has_warned, true) {
                    tracing::warn!("this server can't save or load games, as a script wants");
                }
                continue;
            };
            if self.maps.len() < MAX_FAILED && !self.maps.contains(&map) {
                self.maps.push_back(map);
            }
        }
    }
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
            wanted: Wanted::default(),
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
        let asks = self.server.take_asks();
        self.wanted.hear(asks);
        while let Some(map) = self.wanted.maps.pop_front() {
            // A script can ask again at every tick.
            if self.failed.contains(&map) || self.failed.len() >= MAX_FAILED {
                continue;
            }
            // If it works, what else the scripts of the last map wanted is over.
            if let Err(error) = self.change_map(&map) {
                let error = project::explain(&*error);
                tracing::warn!(map, error, "can't change the map, as a script wants");
                self.failed.insert(map);
            }
        }
        wait
    }

    /// Goes on with another map, or with this one from its start. Meanwhile the present game
    /// goes on, because players whom the server doesn't answer would give up. If it fails,
    /// that one just stays.
    pub fn change_map(&mut self, name: &str) -> Result<(), Box<dyn Error>> {
        let start = Instant::now();
        let ground = self.play_while(|stage| stage.load(name))??;
        let scene = self.stage.finish(ground)?;
        self.scripts = self.stage.change(&mut self.server, scene)?;
        self.place = place_after(&self.maps, self.place, name);
        self.failed.clear();
        self.wanted.maps.clear();
        tracing::info!(map = name, took = ?start.elapsed(), "changed the map");
        Ok(())
    }

    /// Lets the game go on until this is done, on a thread of its own.
    fn play_while<T: Send>(
        &mut self,
        work: impl FnOnce(&Stage) -> T + Send,
    ) -> Result<T, Box<dyn Error>> {
        let Self {
            stage,
            server,
            started,
            wanted,
            ..
        } = self;
        let stage = &*stage;
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new().name("map".into());
            let worker = worker.spawn_scoped(scope, move || work(stage))?;
            while !worker.is_finished() {
                let wait = server.update(started.elapsed());
                // One map at a time. The others count if this one fails.
                wanted.hear(server.take_asks());
                std::thread::sleep(wait);
            }
            let done = worker.join();
            done.map_err(|_| "the program made a mistake with this map".into())
        })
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
