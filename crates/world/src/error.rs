// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, MAX_LINKED, world::MAX_ENTITIES};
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
    /// The property can only have certain texts, which `choices` lists.
    NoChoice {
        property: String,
        text: String,
        choices: String,
    },
    /// A map refers to an entity by a name that nothing in the map has.
    UnknownTarget {
        property: String,
        target: String,
    },
    /// A property refers to an entity of a type that is no use there.
    WrongTarget {
        property: String,
        target: String,
        type_name: String,
    },
    /// A map has no path with this name.
    UnknownPath {
        property: String,
        path: String,
    },
    /// An entity links to one that nothing can activate.
    NotActivatable {
        property: String,
        target: String,
    },
    /// More than [`MAX_LINKED`] entities.
    TooManyLinked {
        property: String,
    },
    /// This type does nothing without shapes, and the map gives it none.
    NeedsShapes {
        type_name: String,
    },
    /// The entity has no shapes in the map.
    NoBody(EntityId),
    /// The entity was removed.
    Removed(EntityId),
    TooManyEntities,
    /// Entities start each other so often that the rest has to be left out.
    TooManyActivations,
    /// The game has no action of its own with this name.
    UnknownAction {
        name: String,
        known: Vec<String>,
    },
    /// Bytes for [`World::restore`](crate::World::restore) are not what a world saved.
    BadSave(&'static str),
    /// See [`World::keep`](crate::World::keep).
    CantKeep(&'static str),
    /// See [`World::set_rule`](crate::World::set_rule).
    BadRule(&'static str),
    /// The logic of an entity gave up, for a reason of its own.
    Logic(String),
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
            Self::UnknownAction { name, known } => {
                write!(f, "the game has no action {} of its own, ", Quoted(name))?;
                match known.is_empty() {
                    true => write!(f, "or any other"),
                    false => write!(f, "only {}", known.join(", ")),
                }
            }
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
            Self::NoChoice {
                property,
                text,
                choices,
            } => write!(
                f,
                "{} needs one of {choices}, not {}",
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
            Self::WrongTarget {
                property,
                target,
                type_name,
            } => write!(
                f,
                "{} refers to {}, which is not a {}",
                Quoted(property),
                Quoted(target),
                Quoted(type_name)
            ),
            Self::UnknownPath { property, path } => write!(
                f,
                "{} names the path {}, which does not exist",
                Quoted(property),
                Quoted(path)
            ),
            Self::NotActivatable { property, target } => write!(
                f,
                "{} refers to {}, which can't be activated",
                Quoted(property),
                Quoted(target)
            ),
            Self::TooManyLinked { property } => write!(
                f,
                "{} refers to more than {MAX_LINKED} entities, so only the first are activated",
                Quoted(property)
            ),
            Self::NeedsShapes { type_name } => write!(
                f,
                "this {} has no shapes: give it a name, and add \"entity\" and that name to a box or wedge",
                Quoted(type_name)
            ),
            Self::NoBody(id) => write!(f, "entity {id} has no shapes"),
            Self::Removed(id) => write!(f, "entity {id} no longer exists"),
            Self::TooManyActivations => {
                write!(f, "too many entities are activated at the same time")
            }
            Self::BadSave(why) => write!(f, "can't restore a saved world: {why}"),
            Self::CantKeep(why) => write!(f, "can't keep this value: {why}"),
            Self::BadRule(why) => write!(f, "can't set this rule: {why}"),
            Self::Logic(reason) => f.write_str(reason),
            Self::TooManyEntities => write!(f, "the world is full ({MAX_ENTITIES} entities)"),
        }
    }
}

impl std::error::Error for Error {}
