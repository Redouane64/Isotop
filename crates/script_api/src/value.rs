// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use serde::Serialize;
use std::fmt;
use world::{EntityId, PlayerId};

/// Values in one [`Value::List`]. Longer ones are refused.
pub const MAX_LIST: usize = 1000;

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
    /// Someone who plays, or did. Scripts can't make these either, and never take
    /// one for an entity.
    Player(PlayerId),
    /// At most [`MAX_LIST`] values. None of them is a list or nothing, so that
    /// every language can hold one and nobody has to follow lists in lists. Like
    /// everything else it is a copy: changing it changes nothing in the engine.
    List(Vec<Value>),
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
    Player,
    /// Values that are all of one kind, which is never a list itself.
    List(&'static Kind),
    /// A value of any of these kinds.
    Any,
}

impl Value {
    /// Never [`Kind::Any`]. A list is one of that, whatever it holds. `None` for
    /// [`Value::Nothing`].
    pub fn kind(&self) -> Option<Kind> {
        match self {
            Self::Nothing => None,
            Self::Bool(_) => Some(Kind::Bool),
            Self::Number(_) => Some(Kind::Number),
            Self::Text(_) => Some(Kind::Text),
            Self::Vector(_) => Some(Kind::Vector),
            Self::Entity(_) => Some(Kind::Entity),
            Self::Player(_) => Some(Kind::Player),
            Self::List(_) => Some(Kind::List(&Kind::Any)),
        }
    }

    /// The engine can't save or compare infinity and "not a number".
    pub(crate) fn is_finite(&self) -> bool {
        match self {
            Self::Number(number) => number.is_finite(),
            Self::Vector(vector) => vector.is_finite(),
            Self::List(values) => values.iter().all(Self::is_finite),
            _ => true,
        }
    }
}

impl Kind {
    /// Whether a value of the kind `found` will do.
    pub(crate) fn takes(self, found: Self) -> bool {
        self == Self::Any
            || self == found
            || matches!((self, found), (Self::List(_), Self::List(_)))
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
            Self::Player => "player",
            Self::List(Self::Bool) => "list of yes or no",
            Self::List(Self::Number) => "list of numbers",
            Self::List(Self::Text) => "list of texts",
            Self::List(Self::Vector) => "list of vectors",
            Self::List(Self::Entity) => "list of entities",
            Self::List(Self::Player) => "list of players",
            Self::List(Self::Any | Self::List(_)) => "list",
            Self::Any => "any value",
        })
    }
}
