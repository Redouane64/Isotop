// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, PlayerId, World};

/// Entities that one link activates.
pub const MAX_LINKED: usize = 64;
/// Names to look up, entities to activate through links and entities to find by their type
/// in one step. Together
/// with the limit above it keeps a hostile map, where everything starts
/// everything, from holding up the game.
const MAX_ACTIVATIONS: usize = 8192;

impl World {
    /// Starts an entity. Its logic notices when it runs next, in this step or
    /// the following one. Starting it several times until then is the same as
    /// once.
    pub fn activate(&mut self, id: EntityId) -> Result<(), Error> {
        self.activate_by(id, None)
    }

    /// The same, because of what a player did.
    pub fn activate_by(&mut self, id: EntityId, player: Option<PlayerId>) -> Result<(), Error> {
        self.set_user(id, player)?;
        self.set_activated(id, true)?;
        self.add_activated(id);
        Ok(())
    }

    /// Starts what a property from [`EntityType::links`](crate::EntityType::links)
    /// names, up to [`MAX_LINKED`] entities. Fails if this happens thousands of
    /// times in one step. Still works for an entity removed or shattered in this step.
    pub fn activate_linked(&mut self, id: EntityId, property: &str) -> Result<(), Error> {
        let user = self.user_or_removed(id)?;
        let mut linked = self.linked(id, property)?.into_iter();
        linked.try_for_each(|id| self.activate_by(id, user))
    }

    /// What [`Self::activate_linked`] would start, with the same limits.
    pub fn linked(&mut self, id: EntityId, property: &str) -> Result<Vec<EntityId>, Error> {
        if self.activations > MAX_ACTIVATIONS {
            return Err(Error::TooManyActivations);
        }
        let names = self.link_names(id, property)?;
        let names = names.split_whitespace().take(MAX_LINKED);
        let count = names.clone().count();
        let linked = names.flat_map(|name| self.find(name));
        let linked: Vec<EntityId> = linked.take(MAX_LINKED).collect();
        self.activations += count + linked.len();
        Ok(linked)
    }

    fn user_or_removed(&self, id: EntityId) -> Result<Option<PlayerId>, Error> {
        let user = match self.entity(id) {
            Ok(entity) => entity.user,
            Err(error) => self.removed(id).ok_or(error)?.user,
        };
        Ok(user.filter(|user| self.player(*user).is_some()))
    }

    fn link_names(&self, id: EntityId, property: &str) -> Result<&str, Error> {
        let (type_index, values) = match self.entity(id) {
            Ok(entity) => (entity.type_index, entity.values.as_slice()),
            Err(error) => {
                let removed = self.removed(id).ok_or(error)?;
                (removed.type_index, removed.values.as_slice())
            }
        };
        let index = self.types().list[type_index].index_of(property)?;
        let value = &values[index];
        <&str>::try_from(value).map_err(|()| Error::WrongKind {
            property: property.into(),
            holds: value.kind(),
        })
    }

    /// Every entity of a type, oldest first. Fails if this finds thousands in one step.
    pub fn find_type(&mut self, type_name: &str) -> Result<Vec<EntityId>, Error> {
        if self.activations > MAX_ACTIVATIONS {
            return Err(Error::TooManyActivations);
        }
        let wanted = self.types().position(type_name);
        let wanted = wanted.map_err(|_| Error::UnknownType(type_name.into()))?;
        let is_wanted = |id: &EntityId| self.entity(*id).is_ok_and(|e| e.type_index == wanted);
        let found: Vec<EntityId> = self.ids().filter(is_wanted).collect();
        self.activations += found.len();
        Ok(found)
    }

    /// Whether something has started this entity since the last call.
    pub fn take_activation(&mut self, id: EntityId) -> Result<bool, Error> {
        let activated = self.entity(id)?.activated;
        if activated {
            self.set_activated(id, false)?;
        }
        Ok(activated)
    }

    /// What is wrong with the names in a link, among the entities created since
    /// `first`.
    pub(crate) fn broken_links(&self, property: &str, names: &str, first: u64) -> Vec<Error> {
        let mut errors = Vec::new();
        let mut count = 0;
        for name in names.split_whitespace() {
            let mut found = self.find_since(first, name).peekable();
            let (property, target) = (property.into(), name.into());
            if found.peek().is_none() {
                errors.push(Error::UnknownTarget { property, target });
                continue;
            }
            // Counting any further would not change the answer.
            let found: Vec<EntityId> = found.take(MAX_LINKED + 1).collect();
            count += found.len();
            let activatable = |id: &EntityId| self.type_of(*id).is_ok_and(|t| t.is_activatable());
            if !found.iter().all(activatable) {
                errors.push(Error::NotActivatable { property, target });
            }
        }
        if count > MAX_LINKED {
            let property = property.into();
            errors.push(Error::TooManyLinked { property });
        }
        errors
    }
}
