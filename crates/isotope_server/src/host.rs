// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The running server and everything that belongs to it, for the commands.

use crate::bans::Bans;
use crate::stage::{Ground, Stage};
use content::LiveScripts;
use game_server::Server;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::error::Error;
use std::io;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use world::{Ask, Value};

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
    pub stage: Arc<Stage>,
    scripts: Option<LiveScripts>,
    started: Instant,
    stops: Option<Instant>,
    /// What scripts on this map asked for in vain.
    failed: BTreeSet<String>,
    /// The maps that scripts asked for, in their order, each once. What they kept until then
    /// goes along, because the present map only goes on until the next one is ready.
    wanted: VecDeque<(String, Kept)>,
    has_warned: bool,
    loading: Option<Loading>,
    done: Vec<Change>,
}

type Kept = BTreeMap<String, Value>;

/// Who gave a command, and waits for the answer.
#[derive(Clone, Copy)]
pub enum Origin {
    Terminal,
    /// From elsewhere, with [`Order::id`](game_server::Order::id).
    Order(u64),
}

/// A map that is prepared while the game goes on.
struct Loading {
    map: String,
    /// `None` if it was no script that asked.
    kept: Option<Kept>,
    origin: Option<Origin>,
    start: Instant,
    worker: JoinHandle<Result<Ground, project::Error>>,
}

/// What became of a change of the map that someone asked for.
pub struct Change {
    pub origin: Origin,
    pub map: String,
    /// Or why the game goes on as it was.
    pub result: Result<(), String>,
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
            stage: Arc::new(stage),
            scripts,
            started: Instant::now(),
            stops: None,
            failed: BTreeSet::new(),
            wanted: VecDeque::new(),
            has_warned: false,
            loading: None,
            done: Vec::new(),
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
        self.hear_asks();
        if let Some(loading) = self.loading.take_if(|loading| loading.worker.is_finished()) {
            self.finish(loading);
        }
        while self.loading.is_none()
            && let Some((map, kept)) = self.wanted.pop_front()
        {
            // A script can ask again at every tick.
            if self.failed.contains(&map) || self.failed.len() >= MAX_FAILED {
                continue;
            }
            if let Err(error) = self.load(&map, Some(kept)) {
                tracing::warn!(map, %error, "can't change the map, as a script wants");
                self.failed.insert(map);
            }
        }
        wait
    }

    fn hear_asks(&mut self) {
        for ask in self.server.take_asks() {
            let Ask::ChangeMap { map, .. } = ask else {
                if !std::mem::replace(&mut self.has_warned, true) {
                    tracing::warn!("this server can't save or load games, as a script wants");
                }
                continue;
            };
            let loading = self.loading.as_ref();
            let is_known = self.failed.contains(&map)
                || self.wanted.iter().any(|(wanted, _)| *wanted == map)
                || loading.is_some_and(|loading| loading.kept.is_some() && loading.map == map);
            if !is_known && self.wanted.len() < MAX_FAILED {
                let kept = self.server.world().kept().clone();
                self.wanted.push_back((map, kept));
            }
        }
    }

    /// Goes on with another map, or with this one from its start, once it is ready. Until
    /// then the present game goes on, because players whom the server doesn't answer would
    /// give up. [`take_changes`](Self::take_changes) says what became of it.
    pub fn change_map(&mut self, name: &str) -> Result<(), String> {
        if let Some(Loading { map, .. }) = &self.loading {
            return Err(format!("{map} still loads. Try again when it is ready"));
        }
        self.load(name, None).map_err(|error| error.to_string())
    }

    fn load(&mut self, name: &str, kept: Option<Kept>) -> io::Result<()> {
        let (stage, map) = (self.stage.clone(), name.to_string());
        let worker = std::thread::Builder::new().name("map".into());
        self.loading = Some(Loading {
            map: name.into(),
            kept,
            origin: None,
            start: Instant::now(),
            worker: worker.spawn(move || stage.load(&map))?,
        });
        Ok(())
    }

    /// Whether the last command began to change the map. Then this one gets the answer.
    pub fn answer_later(&mut self, to: Origin) -> bool {
        let loading = self.loading.as_mut();
        let begun = loading.filter(|loading| loading.kept.is_none() && loading.origin.is_none());
        begun.is_some_and(|loading| {
            loading.origin = Some(to);
            true
        })
    }

    /// Those that are over since the last call, and that a command asked for.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.done)
    }

    fn finish(&mut self, loading: Loading) {
        let Loading {
            map,
            kept,
            origin,
            start,
            worker,
        } = loading;
        let is_asked_by_script = kept.is_some();
        let result = self.begin(&map, kept, worker);
        let result = result.map_err(|error| project::explain(&*error));
        match &result {
            Ok(()) => tracing::info!(map, took = ?start.elapsed(), "changed the map"),
            Err(error) if is_asked_by_script => {
                tracing::warn!(map, error, "can't change the map, as a script wants");
                self.failed.insert(map.clone());
            }
            Err(error) => tracing::warn!(map, error, "can't change the map"),
        }
        self.done.extend(origin.map(|origin| Change {
            origin,
            map,
            result,
        }));
    }

    fn begin(
        &mut self,
        map: &str,
        kept: Option<Kept>,
        worker: JoinHandle<Result<Ground, project::Error>>,
    ) -> Result<(), Box<dyn Error>> {
        let ground = worker.join();
        let ground = ground.map_err(|_| "the program made a mistake with this map")??;
        let scene = self.stage.finish(ground)?;
        self.scripts = self.stage.change(&mut self.server, scene, kept)?;
        self.place = place_after(&self.maps, self.place, map);
        self.failed.clear();
        // What else the scripts of the last map wanted is over.
        self.wanted.clear();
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
