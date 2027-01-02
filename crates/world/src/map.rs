// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::world::FromMap;
use crate::{Body, EntityId, Error, Meaning, Role, Value, World};
use glam::Vec3;
use save_format::Checksum;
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
    /// those that lead nowhere give a warning too. Set the paths of the map before.
    pub fn create_from_map(&mut self, entities: &[MapEntity]) -> MapWarnings {
        let mut warnings = MapWarnings::default();
        let first = self.next_order();
        let mut created = Vec::new();
        for (entity, source) in entities.iter().enumerate() {
            match self.create_named(source) {
                Ok(id) => {
                    created.push((entity, id));
                    self.remember(entity, source, id);
                }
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
        for &(entity, id) in &created {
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
        for (entity, id) in created {
            let checks = self.type_of(id).map(|t| t.checks.clone());
            let failed = checks.into_iter().flatten();
            for error in failed.filter_map(|check| check(self, id).err()) {
                warnings.add(entity, error);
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

    /// For saved games, which a later version of the map can load.
    fn remember(&mut self, entity: usize, source: &MapEntity, id: EntityId) {
        let Ok(new) = self.entity(id) else { return };
        let (type_index, body) = (new.type_index, source.body);
        let mut checksum = Checksum::default();
        // Their order makes no difference, as long as none is repeated.
        let mut properties = source.properties.clone();
        properties.retain(|(key, _)| *key != "name");
        properties.sort_by_key(|(key, _)| *key);
        for (key, value) in properties {
            checksum.add_text(key);
            checksum.add_text(value);
        }
        let bounds = body
            .iter()
            .flat_map(|body| [body.bounds.min, body.bounds.max]);
        for place in bounds.flat_map(|corner| corner.to_array()) {
            // To the millimetre, whatever calculates it.
            checksum.add_number((f64::from(place) * 1000.0).round());
        }
        self.from_map.push(FromMap {
            entity,
            type_index,
            name: self.name(id).unwrap_or_default().into(),
            checksum: checksum.value(),
            id,
        });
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
        let entity_type = self.type_of(id)?;
        let setting = &entity_type.properties()[entity_type.index_of(property)?];
        if setting.role == Role::State {
            return Err(Error::UnknownProperty {
                type_name: entity_type.name().into(),
                property: property.into(),
            });
        }
        let target = match setting.default {
            Value::Entity(_) => self.find_since(first, text).next(),
            _ => None,
        };
        if let (Some(target), Some(type_name)) = (target, &setting.allows.type_name)
            && self.type_of(target)?.name() != type_name
        {
            return Err(Error::WrongTarget {
                property: property.into(),
                target: text.into(),
                type_name: type_name.clone(),
            });
        }
        let value = match target {
            Some(target) => target.into(),
            None => setting.value(text)?,
        };
        if setting.allows.meaning == Some(Meaning::Path)
            && !text.is_empty()
            && self.paths().find(text).is_none()
        {
            return Err(Error::UnknownPath {
                property: property.into(),
                path: text.into(),
            });
        }
        self.set(id, property, value)
    }
}

/// Three numbers with spaces between them, as maps write a position.
pub fn parse_vector(text: &str) -> Option<Vec3> {
    let mut parts = text.split_whitespace().map(|part| part.parse().ok());
    let vector = Vec3::new(parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(vector)
}
