// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The servers that a person knows, in a file of theirs.
//!
//! Where someone plays is personal data. It belongs nowhere else, above all not into the log.

use game_shared::about::MAX_TEXT;
use project::SettingsFile;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;
use std::time::SystemTime;

const DAMAGED: &str = "servers-damaged.toml";
/// Of those that are no favorites.
const MAX_RECENT: usize = 20;
const MAX_FAVORITES: usize = 100;
/// The longest name on the internet, with its port.
const MAX_ADDRESS: usize = 260;
const HEADER: &str = "# Servers for the game: favorites, and where this player was before.\n\n";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct File {
    pub servers: Vec<Saved>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Saved {
    /// As [`net_api::call::full_name`] writes it.
    pub address: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default)]
    pub favorite: bool,
    /// When the person was there last, in seconds since the start of 1970.
    pub joined: Option<u64>,
}

impl SettingsFile for File {
    const FILE: &str = "servers.toml";
}

impl File {
    fn entry(&mut self, address: &str) -> Option<&mut Saved> {
        let all = &mut self.servers;
        let at = all.iter().position(|saved| saved.address == address);
        let at = match at {
            Some(at) => at,
            None if address.len() > MAX_ADDRESS => return None,
            None => {
                all.push(Saved {
                    address: address.into(),
                    name: String::new(),
                    favorite: false,
                    joined: None,
                });
                all.len() - 1
            }
        };
        Some(&mut all[at])
    }

    pub fn set_favorite(&mut self, address: &str, name: &str, is_favorite: bool) {
        let count = self.servers.iter().filter(|saved| saved.favorite).count();
        if is_favorite && count >= MAX_FAVORITES {
            tracing::warn!("there are too many favorites");
            return;
        }
        let Some(saved) = self.entry(address) else {
            return;
        };
        saved.favorite = is_favorite;
        if !name.is_empty() {
            saved.name = plain(name);
        }
        self.tidy();
    }

    pub fn remember(&mut self, address: &str, name: &str) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let now = now.unwrap_or_default().as_secs();
        let latest = self.servers.iter().filter_map(|saved| saved.joined).max();
        let Some(saved) = self.entry(address) else {
            return;
        };
        // The newest also within one second, or after the clock was set back.
        saved.joined = Some(now.max(latest.map_or(0, |latest| latest.saturating_add(1))));
        saved.name = plain(name);
        self.tidy();
    }

    /// Forgets what is of no use, or too much.
    fn tidy(&mut self) {
        let mut seen = std::collections::BTreeSet::new();
        self.servers.retain_mut(|saved| {
            saved.name = plain(&saved.name);
            let is_known = saved.favorite || saved.joined.is_some();
            is_known && saved.address.len() <= MAX_ADDRESS && seen.insert(saved.address.clone())
        });
        let is_recent = |saved: &&Saved| !saved.favorite;
        let recent = self.servers.iter().filter(is_recent);
        let mut times: Vec<_> = recent.filter_map(|saved| saved.joined).collect();
        times.sort_unstable_by(|a, b| b.cmp(a));
        let mut left = MAX_FAVORITES;
        self.servers.retain(|saved| match saved.favorite {
            true => {
                let has_room = left > 0;
                left = left.saturating_sub(1);
                has_room
            }
            false => times
                .get(MAX_RECENT)
                .is_none_or(|first_old| saved.joined > Some(*first_old)),
        });
    }
}

/// A server chose it.
fn plain(name: &str) -> String {
    let name = name.replace(char::is_control, "");
    name[..name.floor_char_boundary(MAX_TEXT)].into()
}

/// Takes the file of a person apart.
pub fn read(bytes: &[u8]) -> Result<File, project::Error> {
    let mut file: File = project::parse(bytes)?;
    file.tidy();
    Ok(file)
}

/// Nothing if there is no file, or if it can't be read.
pub fn open(folder: &Path) -> File {
    find(folder).unwrap_or_else(|error| {
        // Not the text of the error, which can repeat an address.
        let line = error.and_then(|error| error.line);
        tracing::warn!(line, "the file with the servers can't be read");
        File::default()
    })
}

/// The error is `None` if it is not about the contents.
fn find(folder: &Path) -> Result<File, Option<project::Error>> {
    match assets::read_file(&folder.join(File::FILE), File::MAX_BYTES) {
        Ok(bytes) => read(&bytes).map_err(Some),
        Err(assets::Error::Missing) => Ok(File::default()),
        Err(_) => Err(None),
    }
}

/// Changes the file as it is now, because the game can run twice. Returns what is in it.
pub fn change(folder: &Path, change: impl Fn(&mut File)) -> io::Result<File> {
    std::fs::create_dir_all(folder)?;
    let _lock = project::lock_folder(folder);
    let path = folder.join(File::FILE);
    let mut file = match find(folder) {
        Ok(file) => file,
        Err(_) => {
            // A person can still repair it.
            std::fs::rename(&path, folder.join(DAMAGED))?;
            File::default()
        }
    };
    change(&mut file);
    let text = toml_edit::ser::to_string_pretty(&file).map_err(io::Error::other)?;
    project::replace_private_file(&path, format!("{HEADER}{text}").as_bytes())?;
    Ok(file)
}
