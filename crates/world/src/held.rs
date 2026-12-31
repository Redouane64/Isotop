// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sound::is_name;
use crate::{PlayerId, World};
use std::collections::BTreeSet;

/// What a player holds in the hand: a model of the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item(String);

impl Item {
    /// Bytes.
    pub const MAX_NAME: usize = 32;

    /// `name` is the file in the folder `models` without its ending. It can come from a
    /// stranger.
    pub fn new(name: &str) -> Result<Self, String> {
        match is_name(name, Self::MAX_NAME) {
            true => Ok(Self(name.into())),
            false => Err(format!(
                "the name of an item needs small letters, digits, `-` and `_`, at most {}",
                Self::MAX_NAME
            )),
        }
    }

    pub fn name(&self) -> &str {
        &self.0
    }
}

impl World {
    /// Puts something into the hand of a player, instead of what was there, or takes
    /// it away. The same item again counts as a new one.
    pub fn hold(&mut self, player: PlayerId, item: Option<Item>) {
        self.holdings.insert(player);
        match item {
            Some(item) => self.held.insert(player, item),
            None => self.held.remove(&player),
        };
    }

    pub fn held(&self, player: PlayerId) -> Option<&Item> {
        self.held.get(&player)
    }

    /// Who got something into the hand or had it taken away since the last step began.
    /// What a player already holds when a saved game goes on doesn't count.
    pub fn holdings(&self) -> &BTreeSet<PlayerId> {
        &self.holdings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_a_file_in_the_folder_of_models() {
        assert_eq!(Item::new("crow-bar_2").unwrap().name(), "crow-bar_2");
        for bad in ["", "../x", "a/b", "A", "a.glb", "-a", &"a".repeat(33)] {
            assert!(Item::new(bad).is_err(), "{bad:?}");
        }
    }
}
