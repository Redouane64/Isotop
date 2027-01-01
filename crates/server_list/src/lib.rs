// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The servers that a person can choose from: their favorites, those where they were before,
//! and those on their network.
//!
//! Whoever answers can say anything. So a server is known by the address that its answer
//! came from, never by what it says, and its key is checked when someone joins it.

mod saved;
mod search;

pub use saved::read;

use game_shared::DEFAULT_PORT;
use game_shared::about::About;
use net_api::Network;
use net_api::call::full_name;
use saved::{File, Saved};
use search::Search;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A server as the person should see it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    /// To join it. No two have the same.
    pub address: String,
    /// What it is called now, or was when the person was there. Empty if it has no name.
    pub name: String,
    /// What it says now. `None` if it doesn't answer.
    pub about: Option<About>,
    pub delay: Option<Duration>,
    /// It had enough time to answer.
    pub is_silent: bool,
    pub is_favorite: bool,
    pub is_recent: bool,
    pub is_nearby: bool,
}

#[derive(Default)]
pub struct ServerList {
    /// Without one, everything is forgotten in the end.
    folder: Option<PathBuf>,
    saved: File,
    search: Option<Search>,
}

impl ServerList {
    /// With what the person has in this folder.
    pub fn open(folder: Option<&Path>) -> Self {
        Self {
            folder: folder.map(Into::into),
            saved: folder.map(saved::open).unwrap_or_default(),
            search: None,
        }
    }

    /// Looks for servers, and asks those that the person knows. Call it for every frame as
    /// long as someone looks at the list. `now` counts from any fixed moment.
    pub fn update(&mut self, network: &dyn Network, now: Duration) {
        let search = self.search.get_or_insert_with(|| Search::new(network, now));
        let known = self.saved.servers.iter().map(|saved| &*saved.address);
        search.update(network, known, now);
    }

    /// Nobody looks at the list any more.
    pub fn stop(&mut self) {
        self.search = None;
    }

    /// Favorites first, then those where the person was last, and then the others nearby.
    pub fn list(&self) -> Vec<Listed> {
        let mut nearby = self.search.as_ref().map(Search::nearby).unwrap_or_default();
        let mut known: Vec<&Saved> = self.saved.servers.iter().collect();
        // Favorites stay in the order in which they were chosen.
        known.sort_by_key(|saved| match saved.favorite {
            true => (false, 0),
            false => (true, u64::MAX - saved.joined.unwrap_or(0)),
        });
        let mut list: Vec<Listed> = known
            .into_iter()
            .map(|saved| {
                let search = self.search.as_ref();
                let place = search.and_then(|search| search.place(&saved.address));
                let found = nearby.iter().position(|(other, _)| Some(*other) == place);
                let is_nearby = found.map(|found| nearby.remove(found)).is_some();
                let answer = search.zip(place).and_then(|(s, place)| s.answer(place));
                let about = answer.map(|answer| answer.about.clone());
                Listed {
                    address: saved.address.clone(),
                    name: match &about {
                        Some(about) => about.name.clone(),
                        None => saved.name.clone(),
                    },
                    is_silent: about.is_none()
                        && search.is_some_and(|search| search.has_waited(&saved.address)),
                    about,
                    delay: answer.map(|answer| answer.delay()),
                    is_favorite: saved.favorite,
                    is_recent: saved.joined.is_some(),
                    is_nearby,
                }
            })
            .collect();
        list.extend(nearby.into_iter().map(|(_, answer)| Listed {
            address: answer.address().to_string(),
            name: answer.about.name.clone(),
            about: Some(answer.about.clone()),
            delay: Some(answer.delay()),
            is_silent: false,
            is_favorite: false,
            is_recent: false,
            is_nearby: true,
        }));
        list
    }

    /// Keeps this server at the top of the list, or no longer.
    pub fn set_favorite(&mut self, address: &str, is_favorite: bool) {
        let address = full_name(address, DEFAULT_PORT);
        let listed = self.list();
        let listed = listed.into_iter().find(|listed| listed.address == address);
        let name = listed.map(|listed| listed.name).unwrap_or_default();
        self.change(|file| file.set_favorite(&address, &name, is_favorite));
    }

    /// The person is on this server now. `name` is what it is called, or empty.
    pub fn remember(&mut self, address: &str, name: &str) {
        let address = full_name(address, DEFAULT_PORT);
        self.change(|file| file.remember(&address, name));
    }

    fn change(&mut self, change: impl Fn(&mut File)) {
        change(&mut self.saved);
        let Some(folder) = &self.folder else { return };
        match saved::change(folder, change) {
            Ok(file) => self.saved = file,
            // The person can go on with it until the program ends.
            Err(error) => {
                let error = error.kind().to_string();
                tracing::warn!(error, "cannot keep the list of servers");
            }
        }
    }
}

#[cfg(test)]
mod tests;
