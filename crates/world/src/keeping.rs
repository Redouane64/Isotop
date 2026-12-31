// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sound::is_name;
use crate::{Error, Value, World};
use std::collections::BTreeMap;

/// Values that a game can keep.
pub const MAX_KEPT: usize = 256;
/// Bytes in the name of one of them, and in a text.
const MAX_NAME: usize = 32;
const MAX_TEXT: usize = 256;

/// What belongs to the whole game and not to one map, such as the chapter that the
/// player has reached. The program takes it along to the next map and into saved games.
/// [`World::save`] leaves it out.
impl World {
    /// Keeps a value under a name, instead of the one from before, or forgets it.
    /// Entities can't be kept, because they belong to one map.
    pub fn keep(&mut self, name: &str, value: Option<Value>) -> Result<(), Error> {
        if !is_name(name, MAX_NAME) {
            return Err(Error::CantKeep(
                "its name needs small letters, digits, `-` and `_`, at most 32",
            ));
        }
        let Some(value) = value else {
            self.kept.remove(name);
            return Ok(());
        };
        let why = match &value {
            Value::Entity(_) => "an entity belongs to one map",
            Value::Text(text) if text.len() > MAX_TEXT => "a text can have 256 bytes",
            value if !value.is_finite() => "a number must be finite",
            _ if self.kept.len() >= MAX_KEPT && !self.kept.contains_key(name) => {
                "there are 256 values already"
            }
            _ => {
                self.kept.insert(name.into(), value);
                return Ok(());
            }
        };
        Err(Error::CantKeep(why))
    }

    /// Everything that is kept, by name.
    pub fn kept(&self) -> &BTreeMap<String, Value> {
        &self.kept
    }
}
