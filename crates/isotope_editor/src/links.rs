// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which entities of a map refer to which.

use map_api::Entity;
use std::collections::{BTreeSet, HashMap};
use world::{EntityType, EntityTypes, MAX_LINKED, Role, Value};

/// From an entity to each one that it names, as indices, and the property that does so.
/// Never more than `limit`, or a hostile map, where everything refers to everything,
/// would hold up whoever asks.
pub fn links<'a>(
    types: &EntityTypes,
    entities: &'a [Entity],
    limit: usize,
) -> BTreeSet<(usize, usize, &'a str)> {
    let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, entity) in entities.iter().enumerate() {
        let names = entity.properties.iter().filter(|(name, _)| name == "name");
        for (_, name) in names.filter(|_| types.get(&entity.type_name).is_some()) {
            named.entry(name).or_default().push(i);
        }
    }
    let of_name = |name: &str| named.get(name).map_or(&[][..], Vec::as_slice);
    let mut links = BTreeSet::new();
    for (i, entity) in entities.iter().enumerate() {
        let Some(entity_type) = types.get(&entity.type_name) else {
            continue;
        };
        for (property, text) in &entity.properties {
            let mut found = Vec::new();
            match kind(entity_type, property) {
                Some(Kind::Links) => {
                    let names = text.split_whitespace().take(MAX_LINKED);
                    found.extend(names.flat_map(of_name).take(MAX_LINKED));
                }
                Some(Kind::Entity) => found.extend(of_name(text).first()),
                None => {}
            }
            for &to in found {
                if links.len() == limit {
                    return links;
                }
                links.insert((i, to, property.as_str()));
            }
        }
    }
    links
}

enum Kind {
    /// The names of any number of entities.
    Links,
    /// The name of one.
    Entity,
}

fn kind(entity_type: &EntityType, name: &str) -> Option<Kind> {
    let mut properties = entity_type.properties().iter();
    let property = properties.find(|property| property.name == name)?;
    match (property.role, &property.default) {
        (Role::Links, _) => Some(Kind::Links),
        (Role::Setting, Value::Entity(_)) => Some(Kind::Entity),
        _ => None,
    }
}
