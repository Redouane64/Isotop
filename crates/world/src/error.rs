// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, world::MAX_ENTITIES};
use std::fmt;

/// Names and text can come from a map or a script, so messages print them
/// escaped and shortened.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// An entity type can't be registered as described.
    InvalidType {
        type_name: String,
        reason: String,
    },
    UnknownType(String),
    UnknownProperty {
        type_name: String,
        property: String,
    },
    /// The property holds another kind of value than the one read or written.
    WrongKind {
        property: String,
        holds: &'static str,
    },
    /// Infinity and "not a number" can't be saved or compared, so they are refused.
    NotFinite {
        property: String,
    },
    /// Text from a map does not describe the kind of value the property holds.
    BadText {
        property: String,
        text: String,
        expected: &'static str,
    },
    /// A map refers to an entity by a name that nothing in the map has.
    UnknownTarget {
        property: String,
        target: String,
    },
    /// The entity has no shapes in the map.
    NoBody(EntityId),
    /// The entity was removed.
    Removed(EntityId),
    TooManyEntities,
}

/// Keeps one huge name or text from filling the log.
struct Quoted<'a>(&'a str);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0.char_indices().nth(100) {
            Some((end, _)) => write!(f, "{:?}...", &self.0[..end]),
            None => write!(f, "{:?}", self.0),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::InvalidType { type_name, reason } => {
                write!(
                    f,
                    "can't register entity type {}: {reason}",
                    Quoted(type_name)
                )
            }
            Self::UnknownType(name) => write!(f, "there is no entity type {}", Quoted(name)),
            Self::UnknownProperty {
                type_name,
                property,
            } => write!(
                f,
                "{} has no property {}",
                Quoted(type_name),
                Quoted(property)
            ),
            Self::WrongKind { property, holds } => {
                write!(f, "{} holds a {holds}", Quoted(property))
            }
            Self::NotFinite { property } => {
                write!(f, "{} must be a finite number", Quoted(property))
            }
            Self::BadText {
                property,
                text,
                expected,
            } => write!(
                f,
                "{} needs a {expected}, not {}",
                Quoted(property),
                Quoted(text)
            ),
            Self::UnknownTarget { property, target } => {
                write!(
                    f,
                    "{} refers to {}, which does not exist",
                    Quoted(property),
                    Quoted(target)
                )
            }
            Self::NoBody(id) => write!(f, "entity {id} has no shapes"),
            Self::Removed(id) => write!(f, "entity {id} no longer exists"),
            Self::TooManyEntities => write!(f, "the world is full ({MAX_ENTITIES} entities)"),
        }
    }
}

impl std::error::Error for Error {}
