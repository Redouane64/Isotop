// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Entity types that scripts define, in whatever language. They run on the
//! server only. `docs/scripts.md` describes them for people who write scripts.
//!
//! Scripts come from strangers. All of them together get a certain time in each
//! step of the world, and what does not fit waits for a later step.

mod allowed;
mod definition;
mod functions;
mod saving;
mod scripted;
mod surroundings;
mod turns;

pub use functions::{Host, functions};

use script_api::{Error, Languages};
use scripted::{Scripted, Shared};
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
    /// The text of each file as it was tried last, also if that failed.
    tried: BTreeMap<String, String>,
}

struct Definer {
    file: String,
    is_replaceable: bool,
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
    fn load_changed(&mut self, files: Vec<File>, time: Duration) -> (Vec<EntityType>, Vec<Error>) {
        let start = Instant::now();
        let listed: BTreeSet<String> = files.iter().map(|file| file.name.clone()).collect();
        let (mut types, mut errors) = (Vec::new(), Vec::new());
        for file in files {
            if self.tried.get(&file.name) == Some(&file.source) {
                continue;
            }
            self.tried.insert(file.name.clone(), file.source.clone());
            let left = time.saturating_sub(start.elapsed());
            let own = Definer {
                file: file.name.clone(),
                is_replaceable: file.is_replaceable,
            };
            let loaded = Scripted::load(self.shared.clone(), file, left);
            match loaded.and_then(|new| self.take(new, own, &listed)) {
                Ok(entity_type) => types.extend(entity_type),
                Err(error) => errors.push(error),
            }
        }
        (types, errors)
    }

    /// `None` if a script of the project has the type and this one is from a package.
    fn take(
        &mut self,
        entity_type: EntityType,
        own: Definer,
        listed: &BTreeSet<String>,
    ) -> Result<Option<EntityType>, Error> {
        let name = entity_type.name();
        let taken = |by: String| {
            let why = format!("can't register entity type {name:?}: the name is already taken{by}");
            failed(&own.file, why)
        };
        if self.own.contains(name) {
            return Err(taken(String::new()));
        }
        let other = self.definers.get(name);
        let other = other.filter(|other| other.file != own.file && listed.contains(&other.file));
        match other {
            Some(other) if own.is_replaceable && !other.is_replaceable => {
                let (script, by) = (own.file, &other.file);
                tracing::info!(
                    entity_type = name,
                    script,
                    by,
                    "the project replaces a type"
                );
                return Ok(None);
            }
            Some(other) if own.is_replaceable == other.is_replaceable => {
                return Err(taken(format!(" by {}", other.file)));
            }
            _ => {}
        }
        // A type that this file defined before stays, but another file can have it now.
        self.definers.retain(|_, definer| definer.file != own.file);
        let entity_type = entity_type.with_script(&own.file);
        self.definers.insert(entity_type.name().into(), own);
        Ok(Some(entity_type))
    }
}

/// A mistake that belongs to no line.
fn failed(file: &str, message: String) -> Error {
    Error {
        file: file.into(),
        line: None,
        problem: script_api::Problem::Failed(message),
    }
}
