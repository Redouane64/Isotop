// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use super::{Entity, World};
use crate::projectile::FlightNews;
use crate::strike::Blow;
use crate::{EntityType, Error, Role, Value};
use std::sync::Arc;

impl World {
    /// Adds a type, or lets a changed one take the place of the one with its name. Its
    /// entities stay, with their properties by name and kind. A setting that still has the
    /// default of before gets the new default. What the type no longer has is forgotten.
    ///
    /// Not for logic: call it between two steps.
    pub fn change_type(&mut self, entity_type: EntityType) -> Result<(), Error> {
        entity_type.check()?;
        let messages = self.messages.count;
        let said = self.talk.count();
        let types = Arc::make_mut(&mut self.types);
        let entities = self
            .slots
            .iter_mut()
            .filter_map(|slot| slot.entity.as_mut());
        match types.position(entity_type.name()) {
            Ok(place) => {
                let old = std::mem::replace(&mut types.list[place], entity_type);
                let new = &types.list[place];
                for entity in entities.filter(|entity| entity.type_index == place) {
                    entity.change_type(&old, new);
                    if new.hears_more {
                        entity.forget_events(messages, said);
                    }
                }
            }
            Err(place) => {
                types.list.insert(place, entity_type);
                for entity in entities.filter(|entity| entity.type_index >= place) {
                    entity.type_index += 1;
                }
            }
        }
        // What goes wrong now is news again, however much did before.
        self.failures = 0;
        self.left_out = 0;
        Ok(())
    }
}

impl Entity {
    fn change_type(&mut self, old: &EntityType, new: &EntityType) {
        let values = new.properties().iter().map(|property| {
            let Ok(place) = old.index_of(&property.name) else {
                return property.default.clone();
            };
            let (before, value) = (&old.properties()[place].default, &self.values[place]);
            let is_untouched = property.role == Role::Setting && value == before;
            match is_same_kind(value, &property.default) && !is_untouched {
                true => value.clone(),
                false => property.default.clone(),
            }
        });
        self.values = values.collect();
        self.failing = false;
    }

    fn forget_events(&mut self, messages: u64, said: u64) {
        self.messages_heard = messages;
        self.said_heard = said;
        self.strikes.clear();
        self.blow = Blow::default();
        self.flight_news = FlightNews::default();
        self.activated = false;
        self.pressed = false;
        self.released = false;
        self.blocked = false;
        self.changed = false;
    }
}

fn is_same_kind(a: &Value, b: &Value) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}
