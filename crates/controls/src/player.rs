// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player changed. It is kept in one file for each game, with a table for each
//! file of controls that the game has.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::{fmt, io};

use project::{MAX_SETTINGS_BYTES, ShortName};
use toml_edit::{Array, DocumentMut, Item, value};

use crate::{Controls, Key};

const FILE: &str = "controls.toml";
/// Where a file goes that can't be read, so that a person can still repair it.
const DAMAGED: &str = "controls-damaged.toml";
/// The table for the controls of the engine. No file of a game can have this name.
const ENGINE: &str = "Isotope";

/// The controls of a game, with what this player changed.
#[derive(Clone, Debug, Default)]
pub struct PlayerControls {
    usual: Controls,
    now: Controls,
    name: Option<ShortName>,
    /// Without one, changes are forgotten.
    folder: Option<PathBuf>,
}

/// Why an action can't get a key.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    NoAction,
    /// The game doesn't let players change the keys of this one. It is the action that
    /// should get the key, or the one that has it.
    Fixed(ShortName),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoAction => write!(f, "the game has no such action"),
            Self::Fixed(name) => write!(f, "the keys of {:?} can't be changed", &**name),
        }
    }
}

impl std::error::Error for Refused {}

impl PlayerControls {
    /// `usual` and `name` come from [`load`](crate::load), and `folder` is the
    /// [`project::game_folder`].
    pub fn new(usual: Controls, name: Option<ShortName>, folder: Option<PathBuf>) -> Self {
        let mut controls = Self {
            now: usual.clone(),
            usual,
            name,
            folder,
        };
        if let Some(file) = controls.read_file() {
            controls.now = controls.usual.with_changes(controls.name.as_ref(), &file);
        }
        controls
    }

    /// The controls to use.
    pub fn now(&self) -> &Controls {
        &self.now
    }

    /// Gives an action this key instead of its others on the keyboard and mouse, or
    /// instead of its others on the controller. Returns the action that had it.
    pub fn change_key(
        &mut self,
        action: &ShortName,
        key: Key,
    ) -> Result<Option<ShortName>, Refused> {
        let fixed = |name: &ShortName| Err(Refused::Fixed(name.clone()));
        match self.now.get(action) {
            None => return Err(Refused::NoAction),
            Some(found) if !found.is_changeable => return fixed(action),
            _ => {}
        }
        let had = match self.now.with_key(key) {
            Some((name, _)) if name == action => None,
            Some((name, found)) if !found.is_changeable => return fixed(name),
            other => other.map(|(name, _)| name.clone()),
        };
        for (name, other) in &mut self.now.actions {
            if name != action {
                other.keys.retain(|other| *other != key);
                continue;
            }
            other
                .keys
                .retain(|other| other.is_controller() != key.is_controller());
            // The first is the one that players are told.
            let at = match key.is_controller() {
                true => other.keys.len(),
                false => 0,
            };
            other.keys.insert(at, key);
        }
        self.keep();
        Ok(had)
    }

    /// Returns to the keys that the game chose.
    pub fn reset(&mut self) {
        self.now = self.usual.clone();
        self.keep();
    }

    fn read_file(&self) -> Option<Vec<u8>> {
        let path = self.folder.as_ref()?.join(FILE);
        match assets::read_file(&path, MAX_SETTINGS_BYTES) {
            Ok(file) => Some(file),
            Err(assets::Error::Missing) => None,
            Err(error) => {
                tracing::warn!(%error, "cannot read the keys that the player changed");
                None
            }
        }
    }

    /// The player can go on with the new keys if they can't be written.
    fn keep(&self) {
        if let Err(error) = self.write() {
            let error = error.kind().to_string();
            tracing::warn!(error, "cannot keep the keys that the player changed");
        }
    }

    fn write(&self) -> io::Result<()> {
        let Some(folder) = &self.folder else {
            return Ok(());
        };
        std::fs::create_dir_all(folder)?;
        // The game can run twice, with other controls.
        let _lock = project::lock_folder(folder);
        let path = folder.join(FILE);
        let mut file = match self.read_file().and_then(|file| parse(&file)) {
            Some(file) => file,
            None => match std::fs::rename(&path, folder.join(DAMAGED)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => DocumentMut::new(),
            },
        };
        let old = file.remove(table_name(self.name.as_ref()));
        let mut table = old
            .and_then(|old| old.into_table().ok())
            .unwrap_or_default();
        // What another version of the game knows stays.
        let now: Vec<_> = self.now.actions().map(|(name, _)| &**name).collect();
        table.retain(|name, _| !now.contains(&name));
        for (name, action) in self.now.actions() {
            if self.usual.get(name).map(|usual| &usual.keys) != Some(&action.keys) {
                let keys: Array = action.keys.iter().map(|key| key.name()).collect();
                table[&**name] = value(keys);
            }
        }
        file.insert(table_name(self.name.as_ref()), Item::Table(table));
        project::replace_file(&path, file.to_string().as_bytes())
    }
}

fn table_name(controls: Option<&ShortName>) -> &str {
    controls.map_or(ENGINE, |name| &**name)
}

fn parse(file: &[u8]) -> Option<DocumentMut> {
    let parsed = std::str::from_utf8(file).ok().map(str::parse);
    match parsed {
        Some(Ok(document)) => Some(document),
        _ => {
            tracing::warn!("the file with the keys that the player changed is damaged");
            None
        }
    }
}

impl Controls {
    /// Reads what a player changed about these. `name` is that of their file. What
    /// doesn't fit, perhaps after an update of the game, is ignored.
    pub fn with_changes(&self, name: Option<&ShortName>, file: &[u8]) -> Self {
        let mut controls = self.clone();
        let file = parse(file);
        let table = file
            .as_ref()
            .and_then(|file| file.get(table_name(name))?.as_table_like());
        let Some(table) = table else {
            return controls;
        };
        let mut taken: HashSet<Key> = self
            .actions
            .values()
            .filter(|action| !action.is_changeable)
            .flat_map(|action| action.keys.iter().copied())
            .collect();
        let mut changed = BTreeMap::new();
        for (action, keys) in table.iter() {
            let found = ShortName::new(action).filter(|name| {
                let found = self.get(name);
                found.is_some_and(|action| action.is_changeable)
            });
            let (Some(name), Some(keys)) = (found, keys.as_array()) else {
                tracing::warn!(action, "ignored changed keys that don't fit the game");
                continue;
            };
            let known: Vec<Key> = keys
                .iter()
                .filter_map(|key| Key::new(key.as_str()?))
                .filter(|key| taken.insert(*key))
                .collect();
            if known.len() < keys.len() {
                tracing::warn!(action, "ignored changed keys that can't be used");
            }
            // An empty list is right: another action took the last key.
            if !known.is_empty() || keys.is_empty() {
                changed.insert(name, known);
            }
        }
        for (name, action) in &mut controls.actions {
            match changed.remove(name) {
                Some(keys) => action.keys = keys,
                None if action.is_changeable => action.keys.retain(|key| !taken.contains(key)),
                None => {}
            }
        }
        controls
    }
}
