// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use super::World;
use crate::{EntityType, Value};

/// A property that its type shares with the players.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedValue<'a> {
    /// The name of the entity.
    pub entity: &'a str,
    pub type_name: &'a str,
    pub property: &'a str,
    pub value: &'a Value,
}

impl World {
    /// All values that players may know, by the names of their entities. Of several with
    /// the same name, the oldest that shares a property counts. Those without a name are
    /// left out, because nobody could ask for them.
    pub fn shared(&self) -> Vec<SharedValue<'_>> {
        let places = |entity_type: &EntityType| {
            let properties = entity_type.properties().iter().enumerate();
            let shared = properties.filter(|(_, property)| property.shared);
            shared.map(|(place, _)| place).collect()
        };
        let places: Vec<Vec<usize>> = self.types.list.iter().map(places).collect();
        let mut all = Vec::new();
        // Most games share nothing, and there can be thousands of entities.
        if places.iter().all(Vec::is_empty) {
            return all;
        }
        for (name, ids) in &self.by_name {
            let first = all.len();
            for entity in ids.values().filter_map(|id| self.entity(*id).ok()) {
                let entity_type = &self.types.list[entity.type_index];
                for &place in &places[entity.type_index] {
                    let property = &*entity_type.properties()[place].name;
                    let is_taken = |other: &SharedValue| other.property == property;
                    if !all[first..].iter().any(is_taken) {
                        all.push(SharedValue {
                            entity: name,
                            type_name: entity_type.name(),
                            property,
                            value: &entity.values[place],
                        });
                    }
                }
            }
        }
        all
    }
}
