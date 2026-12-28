// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, world::MAX_ENTITIES};
use std::fmt;

/// Names and text can come from a map or a script, so messages print them escaped.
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
    /// The entity was removed.
    Removed(EntityId),
    TooManyEntities,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::InvalidType { type_name, reason } => {
                write!(f, "can't register entity type {type_name:?}: {reason}")
            }
            Self::UnknownType(name) => write!(f, "there is no entity type {name:?}"),
            Self::UnknownProperty {
                type_name,
                property,
            } => write!(f, "{type_name:?} has no property {property:?}"),
            Self::WrongKind { property, holds } => write!(f, "{property:?} holds a {holds}"),
            Self::NotFinite { property } => write!(f, "{property:?} must be a finite number"),
            Self::BadText {
                property,
                text,
                expected,
            } => write!(f, "{property:?} needs a {expected}, not {text:?}"),
            Self::UnknownTarget { property, target } => {
                write!(f, "{property:?} refers to {target:?}, which does not exist")
            }
            Self::Removed(id) => write!(f, "entity {id} no longer exists"),
            Self::TooManyEntities => write!(f, "the world is full ({MAX_ENTITIES} entities)"),
        }
    }
}

impl std::error::Error for Error {}
