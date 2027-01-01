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
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::EntityTypes;

/// For all scripts together, in bytes. Each gets an equal part, and none more
/// than [`MAX_MEMORY`].
const ALL_MEMORY: usize = 128 << 20;
const MAX_MEMORY: usize = 8 << 20;
/// To load all scripts, before the game starts.
const LOAD_TIME: Duration = Duration::from_secs(5);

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
    let memory = (ALL_MEMORY / files.len().max(1)).min(MAX_MEMORY);
    let shared = Arc::new(Shared::new(languages, memory, times));
    let start = Instant::now();
    /// The script that defines a type.
    struct Definer {
        file: String,
        is_replaceable: bool,
    }
    let mut definers: HashMap<String, Definer> = HashMap::new();
    let mut errors = Vec::new();
    for file in files {
        let left = LOAD_TIME.saturating_sub(start.elapsed());
        let own = Definer {
            file: file.name.clone(),
            is_replaceable: file.is_replaceable,
        };
        let entity_type = match Scripted::load(shared.clone(), file, left) {
            Ok(entity_type) => entity_type.with_script(&own.file),
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        let name = entity_type.name().to_string();
        let registered = measurements::registering("game_scripts", || types.register(entity_type));
        match (registered, definers.get(&name)) {
            (Ok(()), _) => {
                definers.insert(name, own);
            }
            (Err(_), Some(other)) if own.is_replaceable && !other.is_replaceable => {
                let (script, by) = (own.file, &other.file);
                tracing::info!(
                    entity_type = name,
                    script,
                    by,
                    "the project replaces a type"
                );
            }
            (Err(error), other) => {
                let by = other.map_or_else(String::new, |other| format!(" by {}", other.file));
                errors.push(failed(&own.file, format!("{error}{by}")));
            }
        }
    }
    errors
}

/// A mistake that belongs to no line.
fn failed(file: &str, message: String) -> Error {
    Error {
        file: file.into(),
        line: None,
        problem: script_api::Problem::Failed(message),
    }
}
