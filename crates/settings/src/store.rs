// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::path::{Path, PathBuf};

use project::{Error, MAX_SETTINGS_BYTES, MachineSettings, PlayerSettings, SettingsFile};
use toml_edit::{Document, TableLike};

use crate::edit;
use crate::file::FILE;
use crate::known::{Home, Known};

/// Where settings are stored.
#[derive(Debug, Default)]
pub struct Folders {
    pub user: Option<PathBuf>,
    /// What belongs to one game.
    pub game: Option<PathBuf>,
}

impl Folders {
    pub fn load(&self, all: &mut [Known]) -> Result<(), Error> {
        if let Some(user) = &self.user {
            // These find all mistakes.
            project::load::<PlayerSettings>(user)?;
            project::load::<MachineSettings>(user)?;
        }
        for home in Home::ALL {
            let Some((folder, file)) = self.place(home) else {
                continue;
            };
            let text = match read(folder, file) {
                Ok(text) => text,
                Err(why) => {
                    tracing::warn!(file, why, "the settings of the player can't be read");
                    continue;
                }
            };
            take(&text, all.iter_mut().filter(|known| known.home == home));
        }
        Ok(())
    }

    /// Reads each file again, because the person or another program may have changed
    /// something else in it.
    pub fn save(&self, all: &mut [Known]) {
        for home in Home::ALL {
            let new = all.iter_mut();
            let mut new: Vec<_> = new.filter(|k| k.home == home && k.is_unsaved).collect();
            let Some((folder, file)) = self.place(home).filter(|_| !new.is_empty()) else {
                continue;
            };
            match write(folder, file, home, &new) {
                Ok(()) => new.iter_mut().for_each(|known| known.is_unsaved = false),
                Err(why) => tracing::warn!(file, why, "the settings are not stored"),
            }
        }
    }

    fn place(&self, home: Home) -> Option<(&Path, &'static str)> {
        let (folder, file) = match home {
            Home::Player => (&self.user, PlayerSettings::FILE),
            Home::Machine => (&self.user, MachineSettings::FILE),
            Home::Game => (&self.game, FILE),
        };
        Some((folder.as_deref()?, file))
    }
}

/// A missing file is an empty one.
fn read(folder: &Path, file: &str) -> Result<String, String> {
    match assets::read_file(&folder.join(file), MAX_SETTINGS_BYTES) {
        Err(assets::Error::Missing) => Ok(String::new()),
        found => {
            let bytes = found.map_err(|error| error.to_string())?;
            String::from_utf8(bytes).map_err(|_| "is not text in UTF-8".into())
        }
    }
}

fn write(folder: &Path, file: &str, home: Home, new: &[&mut Known]) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| error.kind().to_string())?;
    // Before reading, or what another program writes in between would be gone.
    let _lock = project::lock_folder(folder);
    let old = read(folder, file)?;
    let mut text = old.clone();
    for known in new {
        text = edit::edit(&text, &known.path, known.stored.as_ref())?;
    }
    if text == old {
        return Ok(());
    }
    // The program would not start with a wrong one.
    let bytes = text.as_bytes();
    match home {
        Home::Player => project::parse::<PlayerSettings>(bytes).map(drop),
        Home::Machine => project::parse::<MachineSettings>(bytes).map(drop),
        Home::Game => Ok(()),
    }
    .map_err(|error| error.to_string())?;
    let written = project::replace_file(&folder.join(file), bytes);
    written.map_err(|error| error.kind().to_string())
}

/// Leaves out what a setting can't be.
fn take<'a>(text: &str, all: impl Iterator<Item = &'a mut Known>) {
    let document = match Document::parse(text) {
        Ok(document) => document,
        Err(error) => {
            tracing::warn!(
                why = error.message(),
                "the settings of the player are no TOML"
            );
            return;
        }
    };
    for known in all {
        let mut item = Some(document.as_item());
        for part in &known.path {
            let table = item.and_then(|item| item.as_table_like());
            item = table.and_then(|table: &dyn TableLike| table.get(part));
        }
        let Some(item) = item else {
            continue;
        };
        let value = edit::read(item);
        // The engine's were checked, but not every game allows all of them.
        let is_fine = |value: &_| known.home != Home::Game || known.kind.allows(value);
        known.stored = value.filter(is_fine);
        if known.stored.is_none() {
            tracing::warn!(
                setting = known.name,
                expected = known.kind.expected(),
                "the player has a wrong value for this setting"
            );
        }
    }
}
