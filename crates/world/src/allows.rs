// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Error, Value};
use serde::Serialize;

/// What a property allows, so that editors can offer the right control for it and agents
/// know what to write. Only `choices` are enforced when a map is read. The logic of an
/// entity still has to cope with numbers outside of the range.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Allows {
    /// The only texts that it can have, if there are any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// Such as `m`, `m/s`, `s` or `degrees`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// By how much a number usually changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meaning: Option<Meaning>,
    /// The type of the entity that it refers to. Loading a map reports others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    /// As a map writes it. It can be empty.
    pub name: String,
    pub description: String,
}

/// What a value stands for, if its kind alone doesn't say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Meaning {
    /// A text that names a material or texture.
    Material,
    /// A text that names a file in `sounds`, without its ending.
    Sound,
    /// The same in `music`.
    Music,
    /// A vector with red, green and blue from 0 to 255.
    Color,
    /// A vector that is a place in the map.
    Place,
    /// A vector from where the entity is to somewhere else, such as where a door goes.
    Way,
    /// A number: the direction in degrees, seen from above. 0 is +X, and 90 is +Y.
    Facing,
    /// A text that names a file in `models`, without its ending, such as `furniture/chair`.
    Model,
    /// A text that names a path of the map. Loading a map reports others.
    Path,
    /// A text that names an action of the game's own, as its controls call it. It can be
    /// empty for none.
    Action,
}

impl Meaning {
    pub const ALL: [Self; 10] = [
        Self::Material,
        Self::Sound,
        Self::Music,
        Self::Color,
        Self::Place,
        Self::Way,
        Self::Facing,
        Self::Model,
        Self::Path,
        Self::Action,
    ];

    /// What scripts and commands call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Material => "material",
            Self::Sound => "sound",
            Self::Music => "music",
            Self::Color => "color",
            Self::Place => "place",
            Self::Way => "way",
            Self::Facing => "facing",
            Self::Model => "model",
            Self::Path => "path",
            Self::Action => "action",
        }
    }

    fn fits(self, value: &Value) -> bool {
        match self {
            Self::Material
            | Self::Sound
            | Self::Music
            | Self::Model
            | Self::Path
            | Self::Action => matches!(value, Value::Text(_)),
            Self::Color | Self::Place | Self::Way => matches!(value, Value::Vector(_)),
            Self::Facing => matches!(value, Value::Number(_)),
        }
    }
}

impl Allows {
    pub fn is_anything(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn check(&self, property: &str, text: &str) -> Result<(), Error> {
        if self.choices.is_empty() || self.choices.iter().any(|choice| choice.name == text) {
            return Ok(());
        }
        let quoted = self
            .choices
            .iter()
            .map(|choice| format!("{:?}", choice.name));
        Err(Error::NoChoice {
            property: property.into(),
            text: text.into(),
            choices: quoted.collect::<Vec<_>>().join(", "),
        })
    }

    /// What is wrong with it for a property with this default.
    pub(crate) fn problem(&self, default: &Value) -> Option<&'static str> {
        let numbers = [self.min, self.max, self.step];
        if numbers.into_iter().flatten().any(|n| !n.is_finite()) {
            return Some("its range is not finite");
        }
        if self.step.is_some_and(|step| step <= 0.0) {
            return Some("its step must be more than 0");
        }
        if self.meaning.is_some_and(|meaning| !meaning.fits(default)) {
            return Some(
                "its meaning needs another kind of value: `material`, `sound`, `music`, \
                 `model`, `path` and `action` a text, `color`, `place` and `way` a vector, and `facing` a number",
            );
        }
        if self.type_name.is_some() && !matches!(default, Value::Entity(_)) {
            return Some("only a reference to an entity has a type");
        }
        let has_range = numbers.into_iter().any(|n| n.is_some());
        match default {
            Value::Text(text) => {
                if has_range {
                    return Some("a text has no range");
                }
                let is_known = self.check("", text).is_ok();
                (!is_known).then_some("its default is none of its choices")
            }
            _ if !self.choices.is_empty() => Some("only a text has choices"),
            Value::Number(number) => {
                let is_low = self.min.is_some_and(|min| *number < min);
                let is_high = self.max.is_some_and(|max| *number > max);
                (is_low || is_high).then_some("its default is outside of its range")
            }
            // Each part has the range.
            Value::Vector(_) => None,
            _ => has_range.then_some("only numbers have a range"),
        }
    }
}
