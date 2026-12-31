// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The state of a world as bytes. Every number is little-endian, and a text or a
//! list begins with its length.

use super::{Entity, MAX_ENTITIES, Slot, World};
use crate::{Body, EntityId, Error, PlayerId, ScreenPlace, ScreenText, Track, Value};
use glam::Vec3;
use physics_api::Motion;
use std::collections::{BTreeMap, HashSet};

const VERSION: u32 = 2;

/// Numbers in properties can't count steps any further.
const MAX_STEPS: u64 = 1 << 53;

/// Nobody ever gets this id, so logic sees that whoever it was has left.
const LEFT: PlayerId = PlayerId::from_bits(u64::MAX);

impl World {
    /// Everything that the world needs to go on later, for [`restore`](Self::restore).
    /// Call it between steps.
    ///
    /// Left out is what only counts for one step, such as sounds, and everything
    /// about players, who get other ids when they come back. To the entities they
    /// have left: they let go of what they used and carried.
    pub fn save(&self) -> Vec<u8> {
        let mut w = Writer(Vec::new());
        w.u32(VERSION);
        w.u64(self.steps);
        w.u64(self.random);
        w.count(self.music.len());
        for (id, track) in &self.music {
            w.u64(id.to_bits());
            w.text(track.name());
        }
        for place in ScreenPlace::ALL {
            let text = self.screens.0.get(&(None, place));
            w.option(text, |w, text| w.text(text.as_str()));
        }

        let entities = || {
            self.ids()
                .filter_map(|id| Some((id, self.entity(id).ok()?)))
        };
        // The position of each type in the save.
        let mut types: BTreeMap<usize, usize> =
            entities().map(|(_, e)| (e.type_index, 0)).collect();
        w.count(types.len());
        for (position, (index, saved)) in types.iter_mut().enumerate() {
            *saved = position;
            let entity_type = &self.types.list[*index];
            w.text(entity_type.name());
            w.count(entity_type.properties().len());
            for property in entity_type.properties() {
                w.text(&property.name);
            }
        }

        w.count(self.slots.len());
        for slot in &self.slots {
            w.u32(slot.generation);
        }
        w.count(self.free.len());
        for index in &self.free {
            w.u32(*index);
        }
        w.count(self.count());
        for (id, entity) in entities() {
            w.u32(id.index);
            w.count(types[&entity.type_index]);
            w.text(&entity.name);
            for value in &entity.values {
                match value {
                    // It could belong to a later entity, and `restore` refuses it.
                    Value::Entity(Some(id)) if !was_given(&self.slots, *id) => {
                        w.value(&Value::Entity(None));
                    }
                    value => w.value(value),
                }
            }
            w.bool(entity.activated);
            w.bool(entity.pressed);
            w.bool(entity.released || entity.holders > 0);
            w.bool(entity.blocked);
            w.bool(entity.changed);
            w.bool(entity.noticed.start);
            w.option(entity.noticed.arrival, Writer::motion);
            w.option(entity.body.as_ref(), Writer::body);
        }
        w.0
    }

    /// Goes on from what [`save`](Self::save) returned. This world must be new: made
    /// with the same map, and without a step yet. Its physics and random numbers may
    /// be set before. If it fails, nothing changes.
    ///
    /// The types may have changed a little: properties that a type no longer has are
    /// ignored, and new ones get their default. The bytes can come from a stranger.
    pub fn restore(&mut self, saved: &[u8]) -> Result<(), Error> {
        let mut r = Reader(saved);
        if r.u32()? != VERSION {
            return Err(Error::BadSave("it is from another version"));
        }
        let steps = r.u64()?;
        if steps > MAX_STEPS {
            return Err(Error::BadSave("it has too many steps"));
        }
        let random = r.u64()?;
        let music = r.list(|r| {
            let id = EntityId::from_bits(r.u64()?);
            let track = Track::new(r.text()?);
            let wrong = |_| Error::BadSave("the name of its music is wrong");
            Ok((id, track.map_err(wrong)?))
        })?;
        let mut texts = BTreeMap::new();
        for place in ScreenPlace::ALL {
            let text = r.option(|r| {
                ScreenText::new(r.text()?)
                    .map_err(|_| Error::BadSave("a text on the screen is wrong"))
            })?;
            texts.extend(text.map(|text| ((None, place), text)));
        }

        let types = r.list(|r| self.read_type(r))?;
        let mut slots = r.list(|r| {
            Ok(Slot {
                generation: r.u32()?,
                entity: None,
            })
        })?;
        if slots.len() > MAX_ENTITIES {
            return Err(Error::TooManyEntities);
        }
        let free = r.list(Reader::u32)?;
        let mut is_free = vec![false; slots.len()];
        for index in &free {
            match is_free.get_mut(*index as usize) {
                Some(is_free) if !*is_free => *is_free = true,
                _ => return Err(Error::BadSave("a free place is wrong")),
            }
        }

        let mut by_order = BTreeMap::new();
        let mut by_name: BTreeMap<String, BTreeMap<u64, EntityId>> = BTreeMap::new();
        let mut by_mover = BTreeMap::new();
        let count = r.u32()?;
        for order in 0..u64::from(count) {
            let index = r.u32()?;
            let slot = slots.get_mut(index as usize);
            let slot = slot.filter(|slot| slot.entity.is_none() && !is_free[index as usize]);
            let slot = slot.ok_or(Error::BadSave("the place of an entity is wrong"))?;
            let id = EntityId {
                index,
                generation: slot.generation,
            };
            let entity = self.read_entity(&mut r, &types, order)?;
            by_order.insert(order, id);
            if !entity.name.is_empty() {
                let ids = by_name.entry(entity.name.clone()).or_default();
                ids.insert(order, id);
            }
            if let Some(body) = &entity.body
                && by_mover.insert(body.mover, id).is_some()
            {
                return Err(Error::BadSave("two entities have the same shapes"));
            }
            slot.entity = Some(entity);
        }
        if !r.0.is_empty() {
            return Err(Error::BadSave("something follows after its end"));
        }
        let mut values = slots.iter().flat_map(|slot| &slot.entity);
        if !values.all(|entity| {
            entity.values.iter().all(|value| match value {
                Value::Entity(Some(id)) => was_given(&slots, *id),
                _ => true,
            })
        }) {
            return Err(Error::BadSave("it refers to an entity that never existed"));
        }

        let mut playing = HashSet::new();
        if !music.iter().all(|(id, _)| {
            let slot = slots.get(id.index as usize);
            let is_there = |slot: &Slot| slot.generation == id.generation && slot.entity.is_some();
            slot.is_some_and(is_there) && playing.insert(*id)
        }) {
            return Err(Error::BadSave("the entity that plays its music is wrong"));
        }

        self.steps = steps;
        self.random = random;
        self.music = music;
        self.screens.0 = texts;
        self.slots = slots;
        self.free = free;
        self.by_order = by_order;
        self.by_name = by_name;
        self.by_mover = by_mover;
        self.next_order = count.into();
        Ok(())
    }

    fn read_type(&self, r: &mut Reader) -> Result<SavedType, Error> {
        let name = r.text()?;
        let unknown = |_| Error::UnknownType(name.into());
        let index = self.types.position(name).map_err(unknown)?;
        let entity_type = &self.types.list[index];
        Ok(SavedType {
            index,
            properties: r.list(|r| Ok(entity_type.index_of(r.text()?).ok()))?,
        })
    }

    fn read_entity(
        &self,
        r: &mut Reader,
        types: &[SavedType],
        order: u64,
    ) -> Result<Entity, Error> {
        let saved = types.get(r.u32()? as usize);
        let saved = saved.ok_or(Error::BadSave("the type of an entity is missing"))?;
        let entity_type = &self.types.list[saved.index];
        let mut entity = Entity::new(saved.index, entity_type, order);
        entity.name = r.text()?.into();
        for place in &saved.properties {
            let value = r.value()?;
            if let Some(place) = *place {
                entity.write(place, &entity_type.properties()[place].name, value)?;
            }
        }
        entity.activated = r.bool()?;
        entity.pressed = r.bool()?;
        entity.released = r.bool()?;
        entity.blocked = r.bool()?;
        entity.changed = r.bool()?;
        entity.noticed.start = r.bool()?;
        entity.noticed.arrival = r.option(Reader::motion)?;
        entity.body = r.option(|r| self.read_body(r))?;
        Ok(entity)
    }

    /// The shapes themselves come from the map.
    fn read_body(&self, r: &mut Reader) -> Result<Body, Error> {
        let id = self.entity_of(r.u32()? as usize);
        let id = id.ok_or(Error::BadSave("the map lacks the shapes of an entity"))?;
        Ok(Body {
            motion: r.motion()?,
            jumped: r.bool()?,
            hidden: r.bool()?,
            is_there: r.bool()?,
            blocked: r.bool()?,
            loose: r.bool()?,
            carried_by: r.bool()?.then_some(LEFT),
            pressed: r.option(Reader::u32)?,
            ..*self.body(id)?
        })
    }
}

/// Whether an entity has this id or had it once, so that no later one gets it.
fn was_given(slots: &[Slot], id: EntityId) -> bool {
    slots.get(id.index as usize).is_some_and(|slot| {
        id.generation < slot.generation || id.generation == slot.generation && slot.entity.is_some()
    })
}

struct SavedType {
    /// In `EntityTypes::list`.
    index: usize,
    /// Where the type has each property now, in the order of the saved values.
    properties: Vec<Option<usize>>,
}

struct Writer(Vec<u8>);

impl Writer {
    fn u32(&mut self, value: u32) {
        self.0.extend(value.to_le_bytes());
    }
    fn u64(&mut self, value: u64) {
        self.0.extend(value.to_le_bytes());
    }
    fn bool(&mut self, value: bool) {
        self.0.push(value.into());
    }
    fn count(&mut self, count: usize) {
        self.u32(count as u32);
    }
    fn text(&mut self, text: &str) {
        self.count(text.len());
        self.0.extend(text.as_bytes());
    }
    fn vec3(&mut self, vector: Vec3) {
        let bytes = vector.to_array().map(f32::to_le_bytes);
        self.0.extend(bytes.as_flattened());
    }
    fn option<T>(&mut self, value: Option<T>, write: impl FnOnce(&mut Self, T)) {
        self.bool(value.is_some());
        if let Some(value) = value {
            write(self, value);
        }
    }
    fn value(&mut self, value: &Value) {
        match value {
            Value::Bool(value) => {
                self.0.push(0);
                self.bool(*value);
            }
            Value::Number(number) => {
                self.0.push(1);
                self.u64(number.to_bits());
            }
            Value::Text(text) => {
                self.0.push(2);
                self.text(text);
            }
            Value::Vector(vector) => {
                self.0.push(3);
                self.vec3(*vector);
            }
            Value::Entity(id) => {
                self.0.push(4);
                self.option(*id, |w, id| w.u64(id.to_bits()));
            }
        }
    }
    fn motion(&mut self, motion: Motion) {
        self.vec3(motion.end());
        self.option(motion.path(), |w, (from, start, ticks)| {
            w.vec3(from);
            w.u32(start);
            w.u32(ticks);
        });
    }
    fn body(&mut self, body: &Body) {
        self.count(body.mover);
        self.motion(body.motion);
        self.bool(body.jumped);
        self.bool(body.hidden);
        self.bool(body.is_there);
        self.bool(body.blocked);
        self.bool(body.loose);
        self.bool(body.carried_by.is_some());
        self.option(body.pressed, Self::u32);
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let split = self.0.split_at_checked(count);
        let (bytes, rest) = split.ok_or(Error::BadSave("it is cut off"))?;
        self.0 = rest;
        Ok(bytes)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let mut array = [0; N];
        array.copy_from_slice(self.bytes(N)?);
        Ok(array)
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn bool(&mut self) -> Result<bool, Error> {
        match self.array()? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(Error::BadSave("a yes or no is neither")),
        }
    }
    fn text(&mut self) -> Result<&'a str, Error> {
        let length = self.u32()? as usize;
        let text = str::from_utf8(self.bytes(length)?);
        text.map_err(|_| Error::BadSave("a text is not UTF-8"))
    }
    fn vec3(&mut self) -> Result<Vec3, Error> {
        let mut number = || Ok(f32::from_le_bytes(self.array()?));
        Ok(Vec3::new(number()?, number()?, number()?))
    }
    fn option<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<Option<T>, Error> {
        self.bool()?.then(|| read(self)).transpose()
    }
    /// Every item has to take at least a byte, so that a wrong length ends soon.
    fn list<T>(
        &mut self,
        mut read: impl FnMut(&mut Self) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        (0..self.u32()?).map(|_| read(self)).collect()
    }
    fn value(&mut self) -> Result<Value, Error> {
        Ok(match self.array()? {
            [0] => Value::Bool(self.bool()?),
            [1] => Value::Number(f64::from_bits(self.u64()?)),
            [2] => self.text()?.into(),
            [3] => Value::Vector(self.vec3()?),
            [4] => Value::Entity(self.option(|r| Ok(EntityId::from_bits(r.u64()?)))?),
            _ => return Err(Error::BadSave("a value is of no known kind")),
        })
    }
    fn motion(&mut self) -> Result<Motion, Error> {
        let to = self.vec3()?;
        let motion = match self.option(|r| Ok((r.vec3()?, r.u32()?, r.u32()?)))? {
            Some((from, start, ticks)) => Motion::new(from, to, start, ticks),
            None => Some(Motion::still(to)).filter(|motion| motion.end() == to),
        };
        motion.ok_or(Error::BadSave("a motion leads too far away"))
    }
}
