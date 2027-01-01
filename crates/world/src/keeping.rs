// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sound::is_name;
use crate::{Error, Value, World};
use std::collections::BTreeMap;

/// Values that a game can keep, and rules that a server can have.
pub const MAX_KEPT: usize = 256;
/// Bytes in the name of one of them, and in a text.
const MAX_NAME: usize = 32;
pub const MAX_KEPT_TEXT: usize = 256;

/// Changes the value of this name, or forgets it. If that can't be, says why.
fn put(
    values: &mut BTreeMap<String, Value>,
    name: &str,
    value: Option<Value>,
) -> Result<(), &'static str> {
    if !is_name(name, MAX_NAME) {
        return Err("its name needs small letters, digits, `-` and `_`, at most 32");
    }
    let Some(value) = value else {
        values.remove(name);
        return Ok(());
    };
    match &value {
        Value::Entity(_) => Err("an entity belongs to one map"),
        Value::Text(text) if text.len() > MAX_KEPT_TEXT => Err("a text can have 256 bytes"),
        value if !value.is_finite() => Err("a number must be finite"),
        _ if values.len() >= MAX_KEPT && !values.contains_key(name) => {
            Err("there are 256 values already")
        }
        _ => {
            values.insert(name.into(), value);
            Ok(())
        }
    }
}

/// What belongs to the whole game and not to one map, such as the chapter that the
/// player has reached. The program takes it along to the next map and into saved games.
/// [`World::save`] leaves it out.
impl World {
    /// Keeps a value under a name, instead of the one from before, or forgets it.
    /// Entities can't be kept, because they belong to one map.
    pub fn keep(&mut self, name: &str, value: Option<Value>) -> Result<(), Error> {
        put(&mut self.kept, name, value).map_err(Error::CantKeep)
    }

    /// Everything that is kept, by name.
    pub fn kept(&self) -> &BTreeMap<String, Value> {
        &self.kept
    }
}

/// What whoever runs a server chose for it. Only the scripts of the game know what it
/// means. It belongs to the server, so neither [`World::save`] nor a saved game has it.
impl World {
    /// Sets a rule, or forgets it. The limits are those of [`World::keep`].
    pub fn set_rule(&mut self, name: &str, value: Option<Value>) -> Result<(), Error> {
        put(&mut self.rules, name, value).map_err(Error::BadRule)
    }

    pub fn rule(&self, name: &str) -> Option<&Value> {
        self.rules.get(name)
    }

    /// All rules, by name.
    pub fn rules(&self) -> &BTreeMap<String, Value> {
        &self.rules
    }
}
