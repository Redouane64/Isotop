// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Body, EntityId, Error, Role, Value, World};
use glam::Vec3;
use std::fmt;

/// An entity as a map file describes it, whatever the format of the file.
#[derive(Clone, Debug, Default)]
pub struct MapEntity<'a> {
    pub type_name: &'a str,
    /// `name` names the entity. If a key is repeated, the last valid one counts.
    pub properties: Vec<(&'a str, &'a str)>,
    /// If the map gives it shapes.
    pub body: Option<Body>,
}

/// Something in a map that was skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct MapWarning {
    /// Position in the list given to [`World::create_from_map`].
    pub entity: usize,
    pub error: Error,
}

/// Keeps a hostile map from filling the memory or the log.
pub const MAX_WARNINGS: usize = 20;

/// Everything in a map that was skipped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapWarnings {
    /// The first [`MAX_WARNINGS`].
    pub first: Vec<MapWarning>,
    pub total: usize,
}

impl MapWarnings {
    fn add(&mut self, entity: usize, error: Error) {
        self.total += 1;
        if self.first.len() < MAX_WARNINGS {
            self.first.push(MapWarning { entity, error });
        }
    }
}

impl fmt::Display for MapWarning {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "map entity {}: {}", self.entity, self.error)
    }
}

impl World {
    /// Creates the entities of a map. An unknown type is skipped, and a bad
    /// property keeps its default. Each gives a warning, for the caller to
    /// report with the file and line.
    ///
    /// Numbers are written `1.5`, vectors `1 2 3`, and booleans `true`, `false`,
    /// `1` or `0`. An entity reference is the name of any entity in the same
    /// map, or empty for none. Links are the names of any number of them, and
    /// those that lead nowhere give a warning too.
    pub fn create_from_map(&mut self, entities: &[MapEntity]) -> MapWarnings {
        let mut warnings = MapWarnings::default();
        let first = self.next_order();
        let mut created = Vec::new();
        for (entity, source) in entities.iter().enumerate() {
            match self.create_named(source) {
                Ok(id) => created.push((entity, id)),
                Err(error) => {
                    let full = error == Error::TooManyEntities;
                    warnings.add(entity, error);
                    if full {
                        break;
                    }
                }
            }
        }
        // Every name must exist first, because references can point forwards.
        for (entity, id) in created {
            let lacks_shapes = |world: &Self| {
                let entity_type = world.type_of(id).ok()?;
                let lacks = entity_type.does_need_shapes() && world.body(id).is_err();
                lacks.then(|| entity_type.name().into())
            };
            if let Some(type_name) = lacks_shapes(self) {
                warnings.add(entity, Error::NeedsShapes { type_name });
            }
            for (property, text) in &entities[entity].properties {
                if *property == "name" {
                    continue;
                }
                if let Err(error) = self.set_from_text(id, property, text, first) {
                    warnings.add(entity, error);
                } else if self.role(id, property) == Ok(Role::Links) {
                    for error in self.broken_links(property, text, first) {
                        warnings.add(entity, error);
                    }
                }
            }
        }
        warnings
    }

    fn create_named(&mut self, source: &MapEntity) -> Result<EntityId, Error> {
        let id = self.create(source.type_name)?;
        let mut names = source.properties.iter().filter(|(key, _)| *key == "name");
        if let Some((_, name)) = names.next_back() {
            self.set_name(id, name)?;
        }
        self.set_body(id, source.body)?;
        Ok(id)
    }

    fn role(&self, id: EntityId, property: &str) -> Result<Role, Error> {
        let entity_type = self.type_of(id)?;
        let index = entity_type.index_of(property)?;
        Ok(entity_type.properties()[index].role)
    }

    fn set_from_text(
        &mut self,
        id: EntityId,
        property: &str,
        text: &str,
        first: u64,
    ) -> Result<(), Error> {
        if self.role(id, property)? == Role::State {
            return Err(Error::UnknownProperty {
                type_name: self.type_of(id)?.name().into(),
                property: property.into(),
            });
        }
        let current = self.value(id, property)?;
        let bad_text = || Error::BadText {
            property: property.into(),
            text: text.into(),
            expected: current.kind(),
        };
        let value = match current {
            Value::Bool(_) => match text {
                "true" | "1" => Value::Bool(true),
                "false" | "0" => Value::Bool(false),
                _ => return Err(bad_text()),
            },
            Value::Number(_) => Value::Number(text.trim().parse().map_err(|_| bad_text())?),
            Value::Text(_) => text.into(),
            Value::Vector(_) => Value::Vector(parse_vector(text).ok_or_else(bad_text)?),
            Value::Entity(_) if text.is_empty() => Value::Entity(None),
            Value::Entity(_) => match self.find_since(first, text).next() {
                Some(target) => target.into(),
                None => {
                    return Err(Error::UnknownTarget {
                        property: property.into(),
                        target: text.into(),
                    });
                }
            },
        };
        self.set(id, property, value)
    }
}

/// Three numbers with spaces between them, as maps write a position.
pub fn parse_vector(text: &str) -> Option<Vec3> {
    let mut parts = text.split_whitespace().map(|part| part.parse().ok());
    let vector = Vec3::new(parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(vector)
}
