// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Entity types that scripts define, in whatever language. They run on the
//! server only. `docs/scripts.md` describes them for people who write scripts.
//!
//! Scripts come from strangers. All of them together get a certain time in each
//! step of the world, and what does not fit waits for a later step.

mod allowed;
mod carrying;
mod control;
mod definition;
mod drawing;
mod falling;
mod functions;
mod lights;
mod paths;
mod saving;
mod scripted;
mod sounds;
mod surroundings;
mod talk;
mod turns;

pub use functions::{Host, functions};

use script_api::{Error, Languages, Problem};
use scripted::{Hears, Scripted, Shared};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::{EntityType, EntityTypes};

/// For all scripts together, in bytes. Each gets an equal part, and none more
/// than [`MAX_MEMORY`].
const ALL_MEMORY: usize = 128 << 20;
const MAX_MEMORY: usize = 8 << 20;
/// To load all scripts, before the game starts.
const LOAD_TIME: Duration = Duration::from_secs(5);
/// The same for those that changed while the game runs, which waits for them.
const RELOAD_TIME: Duration = Duration::from_millis(250);

/// How long the world waits for scripts.
#[derive(Clone, Copy, Debug)]
pub struct Times {
    /// For all scripts together, in one step of the world. The last call that
    /// begins within this time may still take as long as `call`.
    pub step: Duration,
    /// For one call of a script.
    pub call: Duration,
}

/// A step takes a sixtieth of a second, and players, physics and packets need a
/// part of it.
impl Default for Times {
    fn default() -> Self {
        Self {
            step: Duration::from_millis(4),
            call: Duration::from_millis(10),
        }
    }
}

/// A script and its name, which is the path from the project folder. The ending
/// of the name says which language it is in.
#[derive(Clone)]
pub struct File {
    pub name: String,
    pub source: String,
    /// Whether another script may define the same type instead, because this one comes
    /// from a package. The others come first.
    pub is_replaceable: bool,
}

/// Adds the entity type that each script defines. A script with a mistake is
/// left out, and the errors say why.
pub fn register(
    files: Vec<File>,
    languages: Languages,
    times: Times,
    types: &mut EntityTypes,
) -> Vec<Error> {
    Scripts::load(files, languages, times, types).1
}

/// The scripts of a game, to follow their files while it runs.
pub struct Scripts {
    shared: Arc<Shared>,
    /// Types that no script defines.
    own: BTreeSet<String>,
    /// The script behind each other type.
    definers: BTreeMap<String, Definer>,
    /// How each file was tried last, also if that failed.
    tried: BTreeMap<String, Tried>,
}

struct Tried {
    source: String,
    /// Otherwise it is tried again with the next change, because of what other files do.
    is_settled: bool,
    error: Option<Error>,
}

struct Definer {
    file: String,
    is_replaceable: bool,
    hears: Hears,
}

impl Scripts {
    /// Like [`register`].
    pub fn load(
        files: Vec<File>,
        languages: Languages,
        times: Times,
        types: &mut EntityTypes,
    ) -> (Self, Vec<Error>) {
        let memory = (ALL_MEMORY / files.len().max(1)).min(MAX_MEMORY);
        let mut new = Self {
            shared: Arc::new(Shared::new(languages, memory, times)),
            own: types.iter().map(|own| own.name().into()).collect(),
            definers: BTreeMap::new(),
            tried: BTreeMap::new(),
        };
        let (found, mut errors) = new.load_changed(files, LOAD_TIME);
        for entity_type in found {
            let file = entity_type.script().unwrap_or_default().to_string();
            if let Err(error) = types.register(entity_type) {
                errors.push(failed(&file, error.to_string()));
            }
        }
        (new, errors)
    }

    /// Loads what changed in the files while the game runs. `files` are all that there are
    /// now. Returns the types to put in the place of those with their names, or to add.
    ///
    /// After a mistake in a script, which the errors explain once, the one from before goes
    /// on. So does one whose file is missing, because many programs delete a file for a
    /// moment to save it.
    pub fn reload(&mut self, files: Vec<File>) -> (Vec<EntityType>, Vec<Error>) {
        self.load_changed(files, RELOAD_TIME)
    }

    /// `time` is for all of them together.
    fn load_changed(
        &mut self,
        mut files: Vec<File>,
        time: Duration,
    ) -> (Vec<EntityType>, Vec<Error>) {
        let start = Instant::now();
        let listed: BTreeSet<String> = files.iter().map(|file| file.name.clone()).collect();
        let order: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
        files.retain(|file| {
            let tried = self.tried.get(&file.name);
            tried.is_none_or(|tried| !tried.is_settled || tried.source != file.source)
        });
        let count = files.len();
        let mut errors = Vec::new();
        let mut loaded = Vec::new();
        for (place, file) in files.into_iter().enumerate() {
            // What a fast one leaves is for the others.
            let left = time.saturating_sub(start.elapsed()) / (count - place) as u32;
            match Scripted::load(self.shared.clone(), &file, left) {
                Ok((entity_type, hears)) => loaded.push((file, entity_type, hears)),
                Err(error) => {
                    // The computer may just have been busy.
                    let is_settled = error.problem != Problem::TimeLimit;
                    self.settle(file, is_settled, Some(error), &mut errors);
                }
            }
        }
        // A type that a file no longer defines stays, but another file can have it now.
        for (file, entity_type, _) in &loaded {
            self.definers.retain(|name, definer| {
                definer.file != file.name || name.as_str() == entity_type.name()
            });
        }
        let mut types = Vec::new();
        for (file, entity_type, hears) in loaded {
            match self.take(&file, entity_type, hears, &listed) {
                Ok(entity_type) => {
                    self.settle(file, entity_type.is_some(), None, &mut errors);
                    types.extend(entity_type);
                }
                // The name can become free.
                Err(error) => self.settle(file, false, Some(error), &mut errors),
            }
        }
        errors.sort_by_key(|error| order.iter().position(|name| *name == error.file));
        (types, errors)
    }

    /// Remembers how a file was tried, and what is wrong unless that was said before.
    fn settle(
        &mut self,
        file: File,
        is_settled: bool,
        error: Option<Error>,
        errors: &mut Vec<Error>,
    ) {
        let tried = Tried {
            source: file.source,
            is_settled,
            error,
        };
        let before = self.tried.get(&file.name);
        if before.is_none_or(|old| old.source != tried.source || old.error != tried.error) {
            errors.extend(tried.error.clone());
        }
        self.tried.insert(file.name, tried);
    }

    /// `None` if a script of the project has the type and this one is from a package.
    fn take(
        &mut self,
        file: &File,
        entity_type: EntityType,
        hears: Hears,
        listed: &BTreeSet<String>,
    ) -> Result<Option<EntityType>, Error> {
        let name = entity_type.name().to_string();
        let taken = |by: String| {
            let why = format!("can't register entity type {name:?}: the name is already taken{by}");
            Err(failed(&file.name, why))
        };
        if self.own.contains(&name) {
            return taken(String::new());
        }
        let mut entity_type = entity_type
            .with_script(&file.name)
            .of_module("game_scripts");
        if let Some(other) = self.definers.get(&name) {
            if other.file != file.name && listed.contains(&other.file) {
                if file.is_replaceable == other.is_replaceable {
                    return taken(format!(" by {}", other.file));
                }
                if file.is_replaceable {
                    let (script, by) = (&file.name, &other.file);
                    tracing::info!(
                        entity_type = name,
                        script,
                        by,
                        "the project replaces a type"
                    );
                    return Ok(None);
                }
            }
            if !hears.is_subset(&other.hears) {
                entity_type = entity_type.hears_more();
            }
        }
        let own = Definer {
            file: file.name.clone(),
            is_replaceable: file.is_replaceable,
            hears,
        };
        if let Some(other) = self.definers.insert(name, own)
            && other.file != file.name
        {
            // If that file comes back, it has to be tried again.
            self.tried.remove(&other.file);
        }
        Ok(Some(entity_type))
    }
}

/// A mistake that belongs to no line.
fn failed(file: &str, message: String) -> Error {
    Error {
        file: file.into(),
        line: None,
        problem: Problem::Failed(message),
    }
}
