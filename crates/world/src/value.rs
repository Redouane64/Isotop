// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Refers to one entity, and never to a later one that reuses its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntityId {
    pub(crate) index: u32,
    pub(crate) generation: u32,
}

impl EntityId {
    /// The whole id, for a scripting language that keeps it as one number.
    pub fn to_bits(self) -> u64 {
        u64::from(self.index) << 32 | u64::from(self.generation)
    }

    /// Only for what [`Self::to_bits`] returned. Any other number is an id that
    /// may belong to no entity.
    pub const fn from_bits(bits: u64) -> Self {
        Self {
            index: (bits >> 32) as u32,
            generation: bits as u32,
        }
    }
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}", self.index, self.generation)
    }
}

/// Everything an entity can remember.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
    Vector(Vec3),
    Entity(Option<EntityId>),
}

impl Value {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Bool(_) => "true or false value",
            Self::Number(_) => "number",
            Self::Text(_) => "text",
            Self::Vector(_) => "vector",
            Self::Entity(_) => "entity reference",
        }
    }

    /// As a map writes it. A reference is empty, because a map names entities instead.
    pub fn written(&self) -> String {
        match self {
            Self::Bool(value) => value.to_string(),
            Self::Number(value) => value.to_string(),
            Self::Text(value) => value.clone(),
            Self::Vector(value) => format!("{} {} {}", value.x, value.y, value.z),
            Self::Entity(_) => String::new(),
        }
    }

    pub(crate) fn is_finite(&self) -> bool {
        match self {
            Self::Number(number) => number.is_finite(),
            Self::Vector(vector) => vector.is_finite(),
            _ => true,
        }
    }
}

macro_rules! convert {
    ($($variant:ident: $type:ty),*) => {$(
        impl From<$type> for Value {
            fn from(value: $type) -> Self {
                Self::$variant(value)
            }
        }

        impl TryFrom<&Value> for $type {
            type Error = ();

            fn try_from(value: &Value) -> Result<Self, ()> {
                match value {
                    Value::$variant(value) => Ok(value.clone()),
                    _ => Err(()),
                }
            }
        }
    )*};
}

convert!(Bool: bool, Number: f64, Text: String, Vector: Vec3, Entity: Option<EntityId>);

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

impl From<EntityId> for Value {
    fn from(id: EntityId) -> Self {
        Self::Entity(Some(id))
    }
}

impl<'a> TryFrom<&'a Value> for &'a str {
    type Error = ();

    fn try_from(value: &'a Value) -> Result<Self, ()> {
        match value {
            Value::Text(text) => Ok(text),
            _ => Err(()),
        }
    }
}
