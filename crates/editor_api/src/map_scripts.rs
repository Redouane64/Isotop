// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use map_api::Map;
use std::collections::BTreeMap;
use world::{EntityType, EntityTypes};

/// A script that defines the type of an entity in a map.
pub struct MapScript<'a> {
    /// As the type names it. `project::split_package` finds the package in it.
    pub file: &'a str,
    pub entity_type: &'a EntityType,
    /// The entities of this type, as indices into `Map::entities`. Never empty.
    pub entities: Vec<usize>,
}

/// Sorted by type. View scripts are not among them.
pub fn map_scripts<'a>(types: &'a EntityTypes, map: &Map) -> Vec<MapScript<'a>> {
    let mut by_type: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, entity) in map.entities.iter().enumerate() {
        by_type.entry(&entity.type_name).or_default().push(i);
    }
    let scripts = by_type.into_iter().filter_map(|(name, entities)| {
        let entity_type = types.get(name)?;
        Some(MapScript {
            file: entity_type.script()?,
            entity_type,
            entities,
        })
    });
    scripts.collect()
}
