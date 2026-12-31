// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use map_api::Map;

/// A name that no entity has yet, for a new one of this type.
pub fn new_name(type_name: &str, map: &Map) -> String {
    let is_taken = |name: &String| {
        let mut properties = map.entities.iter().flat_map(|entity| &entity.properties);
        properties.any(|(property, value)| property == "name" && value == name)
    };
    let mut names = (1..).map(|i| format!("{type_name}-{i}"));
    names.find(|name| !is_taken(name)).unwrap_or_default()
}
