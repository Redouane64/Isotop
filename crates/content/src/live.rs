// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Follows the scripts of a project while people play it.

use crate::Maps;
use crate::maps::as_errors;
use assets::{Name, Source, Sources, Stamp};
use game_scripts::Scripts;
use project::{Error, Project};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;
use world::EntityType;

/// How often the files are checked. A change counts when two checks in a row agree on it,
/// so that a file is not read while something still writes to it.
const INTERVAL: Duration = Duration::from_millis(200);
const FOLDERS: [&str; 3] = ["scripts", "item-scripts", "view-scripts"];
/// More than a project can have in one folder.
const MAX_FILES: usize = 1000;

/// Notices when the scripts of a project change. A clone notices for itself. The thread
/// behind them ends with the last one.
#[derive(Clone)]
pub struct ScriptWatch {
    /// Counts the changes.
    version: Arc<AtomicU64>,
    seen: u64,
    /// Dropping it ends the thread.
    _stop: Arc<Sender<()>>,
}

impl ScriptWatch {
    /// Start it before reading the scripts, so that it misses no change.
    pub fn start(project: &Project) -> io::Result<Self> {
        let files = project.files().clone();
        let version = Arc::new(AtomicU64::new(0));
        let (stop, stopped) = channel();
        let mut known = stamps(&files);
        let mut last = known.clone();
        let counter = version.clone();
        let watch = move || {
            while stopped.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout) {
                let now = stamps(&files);
                if now == last && now != known {
                    known.clone_from(&now);
                    counter.fetch_add(1, Relaxed);
                }
                last = now;
            }
        };
        std::thread::Builder::new()
            .name("scripts".into())
            .spawn(watch)?;
        Ok(Self {
            version,
            seen: 0,
            _stop: Arc::new(stop),
        })
    }

    /// Whether something changed since the last call.
    pub fn has_changed(&mut self) -> bool {
        let version = self.version.load(Relaxed);
        std::mem::replace(&mut self.seen, version) != version
    }
}

fn stamps(files: &Sources) -> Vec<(String, Option<Stamp>)> {
    let mut found = Vec::new();
    for folder in FOLDERS {
        let entries = Name::new(folder).and_then(|folder| files.list(&folder, MAX_FILES));
        for entry in entries.unwrap_or_default() {
            let name = format!("{folder}/{}", entry.name);
            let stamp = Name::new(&name).ok().and_then(|name| files.stamp(&name));
            found.push((name, stamp));
        }
    }
    found
}

/// The scripts that a running server has, and those that changed since.
pub struct LiveScripts {
    maps: Maps,
    watch: ScriptWatch,
    scripts: Scripts,
    mistakes: Mistakes,
}

/// What a server has to take over.
pub struct ChangedScripts {
    /// To put in the place of those with their names, or to add.
    pub types: Vec<EntityType>,
    /// All item scripts, for `ItemScripts::reload`.
    pub items: Vec<(String, String)>,
}

impl LiveScripts {
    pub(crate) fn new(project: Project, watch: ScriptWatch, scripts: Scripts) -> Self {
        let project = Some(project);
        Self {
            maps: Maps { project },
            watch,
            scripts,
            mistakes: Mistakes::default(),
        }
    }

    /// `None` as long as nothing changed. A script with a mistake goes on as it was, which
    /// the log explains. Call it between two steps.
    pub fn changed(&mut self) -> Option<ChangedScripts> {
        if !self.watch.has_changed() {
            return None;
        }
        let (files, mut unread) = self.maps.script_files();
        let (types, wrong) = self.scripts.reload(files);
        let (items, more) = self.maps.item_files();
        unread.extend(more);
        self.mistakes.log(unread, wrong);
        for entity_type in &types {
            let (name, script) = (entity_type.name(), entity_type.script());
            tracing::info!(entity_type = name, script, "a script changed");
        }
        Some(ChangedScripts { types, items })
    }

    /// Those that the server found in the item scripts.
    pub fn log_mistakes(&self, mistakes: Vec<script_api::Error>) {
        log(&as_errors(mistakes));
    }
}

/// Writes what is wrong with changed scripts to the log.
#[derive(Default)]
pub struct Mistakes {
    /// Files that can't be read are found again with every change.
    unread: Vec<Error>,
}

impl Mistakes {
    pub fn log(&mut self, unread: Vec<Error>, mistakes: Vec<script_api::Error>) {
        log(unread.iter().filter(|error| !self.unread.contains(error)));
        log(&as_errors(mistakes));
        self.unread = unread;
    }
}

fn log<'a>(errors: impl IntoIterator<Item = &'a Error>) {
    for error in errors {
        let (script, line, message) = (&error.file, error.line, &error.message);
        tracing::warn!(script, line, error = message, "did not take over a script");
    }
}
