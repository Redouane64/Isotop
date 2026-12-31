// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::Icon;
use world::{EntityType, Value};

/// The icon that a type names, or else one that fits what the type is. A type that nobody
/// knows gets the default.
pub fn icon_of(known: Option<&EntityType>) -> Icon {
    let Some(known) = known else {
        return Icon::default();
    };
    let has = |name: &str| known.properties().iter().any(|p| p.name == name);
    let own = known.icon().and_then(Icon::from_name);
    own.unwrap_or_else(|| match known {
        _ if known.does_need_shapes() => Icon::Box,
        _ if has("min") && has("max") => Icon::Area,
        _ if makes_sound(known) => Icon::Sound,
        _ if known.is_activatable() => Icon::Zap,
        _ if known.script().is_some() => Icon::Script,
        _ => Icon::default(),
    })
}

/// Whether it has a text called `sound` or `track`.
pub fn makes_sound(known: &EntityType) -> bool {
    known.properties().iter().any(|property| {
        let is_text = matches!(property.default, Value::Text(_));
        is_text && ["sound", "track"].contains(&property.name.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_gets_its_own_icon_or_one_that_fits() {
        let new = || EntityType::new("thing", "");
        let area = new().property("min", 0.0, "").property("max", 0.0, "");
        for (known, expected) in [
            (new().needs_shapes().with_icon("star"), Icon::Star),
            (new().needs_shapes().with_icon("no such icon"), Icon::Box),
            (area.property("sound", "", ""), Icon::Area),
            (new().property("sound", "", "").activatable(), Icon::Sound),
            (new().property("sound", 1.0, "").activatable(), Icon::Zap),
            (new().with_script("scripts/a.luau"), Icon::Script),
            (new(), Icon::Bricks),
        ] {
            assert_eq!(icon_of(Some(&known)), expected);
        }
        assert_eq!(icon_of(None), Icon::Bricks);
    }
}
