// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use serde::Serialize;
use std::fmt;
use world::EntityId;

/// Everything that scripts and the engine can give each other.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// For what is left out or was not found.
    Nothing,
    Bool(bool),
    Number(f64),
    Text(String),
    /// A position or a direction.
    Vector(Vec3),
    /// Scripts can keep and compare ids, but not make their own.
    Entity(EntityId),
}

/// What an input or result has to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bool,
    Number,
    Text,
    Vector,
    Entity,
    /// A value of any of these kinds.
    Any,
}

impl Value {
    /// Never [`Kind::Any`], and `None` for [`Value::Nothing`].
    pub fn kind(&self) -> Option<Kind> {
        match self {
            Self::Nothing => None,
            Self::Bool(_) => Some(Kind::Bool),
            Self::Number(_) => Some(Kind::Number),
            Self::Text(_) => Some(Kind::Text),
            Self::Vector(_) => Some(Kind::Vector),
            Self::Entity(_) => Some(Kind::Entity),
        }
    }

    /// The engine can't save or compare infinity and "not a number".
    pub(crate) fn is_finite(&self) -> bool {
        match self {
            Self::Number(number) => number.is_finite(),
            Self::Vector(vector) => vector.is_finite(),
            _ => true,
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Bool => "yes or no",
            Self::Number => "number",
            Self::Text => "text",
            Self::Vector => "vector",
            Self::Entity => "entity",
            Self::Any => "any value",
        })
    }
}
