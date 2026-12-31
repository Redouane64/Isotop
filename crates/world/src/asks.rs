// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::World;

/// Asks that wait for the program. More in one step make no sense.
const MAX_ASKS: usize = 8;

/// Something that logic can't do by itself, because it goes beyond this world. The
/// program that runs the world decides whether to do it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Save the game under this name.
    Save(String),
    /// Go on from the saved game with this name, or from the newest.
    Load(Option<String>),
    /// End this map and start another. The player appears at the entity there with the
    /// name `place`, or at a spawn.
    ChangeMap { map: String, place: Option<String> },
}

impl World {
    /// Asks the program for something, after this step. The same again changes nothing,
    /// and neither does one too many.
    pub fn ask(&mut self, ask: Ask) {
        if self.asks.len() < MAX_ASKS && !self.asks.contains(&ask) {
            self.asks.push(ask);
        }
    }

    /// What logic has asked for since the last [`take_asks`](Self::take_asks), oldest
    /// first.
    pub fn asks(&self) -> &[Ask] {
        &self.asks
    }

    pub fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }
}
