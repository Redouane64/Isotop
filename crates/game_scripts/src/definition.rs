// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::functions::short;
use world::{Allows, EntityType, Value};

const MAX_NAME: usize = 64;
/// Nothing counts them but memory: with the limits for texts and entities, this bounds
/// what scripts can store. Saves and packets take any number.
const MAX_PROPERTIES: usize = 128;
/// Maps decide with this property whether the use key works.
pub const USE: &str = "use";
/// The step in which the function `timer` runs, or [`NEVER`].
pub const TIMER: &str = "timer";
pub const NEVER: f64 = -1.0;

/// The entity type of a script, while the script is loaded.
#[derive(Default)]
pub struct Definition(Option<EntityType>);

impl Definition {
    pub fn name(&mut self, name: &str, description: &str) -> Result<(), String> {
        // The engine finds functions such as `used` by their names, so that a file with
        // two types could not say whose they are.
        if let Some(first) = &self.0 {
            let first = first.name();
            return Err(format!(
                "a file defines one entity type, because its functions, such as `used`, are \
                 those of `{first}`: give `{name}` a file of its own"
            ));
        }
        check(name)?;
        short(description)?;
        self.0 = Some(EntityType::new(name, description));
        Ok(())
    }

    /// Changes the type, which must have a name by now.
    pub fn change(&mut self, change: impl FnOnce(EntityType) -> EntityType) -> Result<(), String> {
        let named = self.0.take();
        self.0 = Some(change(named.ok_or("call `entity_type` first")?));
        Ok(())
    }

    /// Changes what a property allows that the type has by now.
    pub fn allow(
        &mut self,
        property: &str,
        change: impl FnOnce(&mut Allows),
    ) -> Result<(), String> {
        let entity_type = self.0.as_mut().ok_or("call `entity_type` first")?;
        entity_type.allow_for(property, change)
    }

    /// Whether the type can get this property too.
    pub fn check_property(
        &self,
        name: &str,
        default: &Value,
        description: &str,
    ) -> Result<(), String> {
        check(name)?;
        short(description)?;
        if let Value::Text(text) = default {
            short(text)?;
        }
        if ["name", USE, TIMER].contains(&name) {
            return Err(format!("the engine has a property `{name}` of its own"));
        }
        let properties = self.0.as_ref().map_or(&[][..], EntityType::properties);
        if properties.iter().any(|property| property.name == name) {
            return Err(format!("there already is a property `{name}`"));
        }
        if properties.len() == MAX_PROPERTIES {
            return Err(format!("a type can have {MAX_PROPERTIES} properties"));
        }
        Ok(())
    }

    /// Whether players can know this property.
    pub fn check_shared(&self, name: &str) -> Result<(), String> {
        let properties = self.0.as_ref().map_or(&[][..], EntityType::properties);
        let found = properties.iter().find(|property| property.name == name);
        match found.map(|property| &property.default) {
            Some(Value::Entity(_)) => Err(format!(
                "`{name}` is for an entity, which means nothing to players"
            )),
            Some(_) => Ok(()),
            None => Err(format!("there is no property `{name}` before this line")),
        }
    }

    /// The type, with what belongs to the functions that the script `defines`.
    pub fn finish(self, defines: impl Fn(&str) -> bool) -> Result<EntityType, String> {
        let missing = "the script does not call `entity_type`, so it defines nothing";
        let mut entity_type = self.0.ok_or(missing)?;
        if defines("activated") {
            entity_type = entity_type.activatable();
        }
        if defines("used") || defines("released") {
            entity_type = entity_type.property(USE, true, "Players start it with the use key");
        }
        if defines("timer") {
            entity_type = entity_type.state(TIMER, NEVER, "The step in which its timer runs out");
        }
        Ok(entity_type)
    }
}

/// Names in maps can't have spaces, and any language has to be able to write them.
fn check(name: &str) -> Result<(), String> {
    let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    let starts = name.starts_with(|c: char| c.is_ascii_lowercase());
    match starts && name.len() <= MAX_NAME && name.chars().all(valid) {
        true => Ok(()),
        false => Err(format!(
            "a name needs small letters, digits and `_`, at most {MAX_NAME}, and a letter first"
        )),
    }
}
