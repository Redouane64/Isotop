// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::control::Control;
use crate::falling::Falling;
use crate::held::Item;
use crate::light::Lights;
use crate::messages::{Message, Messages};
use crate::music::Track;
use crate::noticing::Noticed;
use crate::ongoing::Ongoing;
use crate::projectile::{Ended, FlightNews, Projectiles};
use crate::screen::Screens;
use crate::shine::Shine;
use crate::strength::Strength;
use crate::strike::Blow;
use crate::talk::Talk;
use crate::{
    Ask, Body, Burst, Effect, EntityId, EntityType, EntityTypes, Error, Happened, MAX_WARNINGS,
    Player, PlayerId, SharedPhysics, Sight, Sound, Value,
};
use glam::Vec3;
use measurements::Timing;
use paths::Paths;
use physics_api::{Bounds, Pose};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

mod changing;
mod restoring;
mod saving;
mod sharing;

pub use restoring::Restored;
pub use sharing::SharedValue;

/// Keeps a hostile map or a runaway script from using up all memory.
pub const MAX_ENTITIES: usize = 65_536;
/// Removed entities remembered until the next step so `activate_linked` still works
/// right after `shatter` or `remove`.
const MAX_REMOVED: usize = 1024;

/// On each axis, in metres per second. More than any physics lets a player move.
pub const MAX_PUSH: f32 = 1000.0;

pub(crate) struct Entity {
    pub(crate) type_index: usize,
    name: String,
    /// In the order the type lists its properties.
    pub(crate) values: Vec<Value>,
    body: Option<Body>,
    /// Counts up with each creation, unlike the slot, which is reused.
    order: u64,
    /// The last run of its logic failed, so don't log the same failure every step.
    failing: bool,
    /// Something started it, and its logic has not run since.
    pub(crate) activated: bool,
    /// What players did with it since its logic asked.
    pub(crate) pressed: bool,
    pub(crate) released: bool,
    /// How many players hold it.
    pub(crate) holders: u32,
    pub(crate) user: Option<PlayerId>,
    /// Something was in the way since its logic asked.
    pub(crate) blocked: bool,
    /// Another entity changed a property since its logic asked.
    pub(crate) changed: bool,
    pub(crate) noticed: Noticed,
    /// Who struck it since its logic asked, if a player did, and how strongly.
    pub(crate) strikes: Vec<(Option<PlayerId>, f32)>,
    /// How many of the messages it has heard of.
    pub(crate) messages_heard: u64,
    /// The same for what players wrote.
    pub(crate) said_heard: u64,
    /// All blows since its logic asked.
    pub(crate) blow: Blow,
    pub(crate) flight_news: FlightNews,
}

impl Entity {
    /// Without a name, and with default properties.
    fn new(type_index: usize, entity_type: &EntityType, order: u64) -> Self {
        let properties = entity_type.properties().iter();
        Self {
            type_index,
            name: String::new(),
            values: properties.map(|p| p.default.clone()).collect(),
            body: None,
            order,
            failing: false,
            activated: false,
            pressed: false,
            released: false,
            holders: 0,
            user: None,
            blocked: false,
            changed: false,
            noticed: Noticed::default(),
            strikes: Vec::new(),
            messages_heard: 0,
            said_heard: 0,
            blow: Blow::default(),
            flight_news: FlightNews::default(),
        }
    }

    /// Writes the property at this place in the list of its type.
    fn write(&mut self, place: usize, property: &str, value: Value) -> Result<(), Error> {
        let current = &mut self.values[place];
        if std::mem::discriminant(current) != std::mem::discriminant(&value) {
            return Err(Error::WrongKind {
                property: property.into(),
                holds: current.kind(),
            });
        }
        if !value.is_finite() {
            return Err(Error::NotFinite {
                property: property.into(),
            });
        }
        *current = value;
        Ok(())
    }
}

#[derive(Default)]
struct Slot {
    generation: u32,
    entity: Option<Entity>,
}

/// What [`World::activate_linked`] still needs from an entity removed in this step.
pub(crate) struct Removed {
    pub(crate) type_index: usize,
    pub(crate) user: Option<PlayerId>,
    pub(crate) values: Vec<Value>,
}

/// An entity as the map had it at the beginning, to recognize it in a saved game.
pub(crate) struct FromMap {
    /// The position in the list for [`World::create_from_map`].
    pub(crate) entity: usize,
    pub(crate) type_index: usize,
    pub(crate) name: String,
    /// Of everything that the map says about it.
    pub(crate) checksum: u64,
    /// It may have been removed since.
    pub(crate) id: EntityId,
}

pub struct World {
    types: Arc<EntityTypes>,
    slots: Vec<Slot>,
    free: Vec<u32>,
    by_order: BTreeMap<u64, EntityId>,
    /// Entities may share a name, so that one trigger can open several doors.
    by_name: BTreeMap<String, BTreeMap<u64, EntityId>>,
    /// The entity that a map gave each mover.
    pub(crate) by_mover: BTreeMap<usize, EntityId>,
    /// Everything that the map created, in its order.
    pub(crate) from_map: Vec<FromMap>,
    next_order: u64,
    step_length: Duration,
    steps: u64,
    paths: Paths,
    pub(crate) textures: Vec<String>,
    pub(crate) players: Vec<Player>,
    pub(crate) physics: Option<SharedPhysics>,
    pub(crate) sight: Option<Box<dyn Sight>>,
    pub(crate) sounds: Vec<Sound>,
    pub(crate) effects: Vec<(Effect, Option<PlayerId>)>,
    pub(crate) bursts: Vec<Burst>,
    pub(crate) screens: Screens,
    pub(crate) held: BTreeMap<PlayerId, Item>,
    pub(crate) controls: BTreeMap<PlayerId, Control>,
    pub(crate) holdings: BTreeSet<PlayerId>,
    pub(crate) actions: Vec<String>,
    pub(crate) messages: Messages<Message>,
    pub(crate) talk: Talk,
    /// What entities play. Only the last one is heard.
    pub(crate) music: Vec<(EntityId, Track)>,
    /// How the lights of entities shine. All others shine evenly.
    pub(crate) shines: BTreeMap<EntityId, Shine>,
    /// How strong what entities switch is. All others are as the map says.
    pub(crate) strengths: BTreeMap<EntityId, Strength>,
    /// Those that move.
    pub(crate) lights: Lights,
    pub(crate) ongoing: Ongoing,
    pub(crate) doings: Vec<(PlayerId, Option<String>)>,
    pub(crate) falling: Falling,
    pub(crate) projectiles: Projectiles,
    pub(crate) ended: Vec<Ended>,
    /// How many counted during this step.
    pub(crate) blows: usize,
    /// How many were followed during this step, to find out what is near a place.
    pub(crate) lines: usize,
    pub(crate) asks: Vec<Ask>,
    pub(crate) kept: BTreeMap<String, Value>,
    pub(crate) rules: BTreeMap<String, Value>,
    /// What broke during the last step.
    broken: HashSet<EntityId>,
    /// What was removed during the last step, so its links can still be activated.
    removed: HashMap<EntityId, Removed>,
    pub(crate) happened: Happened,
    /// The mover that each player stands on, once something has asked. Only during
    /// a step, while neither players nor movers change their place.
    pub(crate) ridden: Option<RefCell<HashMap<PlayerId, Option<usize>>>>,
    /// What links have started, and what was found by its type, during this step.
    pub(crate) activations: usize,
    /// How often the logic of an entity began to fail.
    failures: usize,
    /// The number of failures that the last summary left out.
    left_out: usize,
    /// Changes with every random number.
    random: u64,
}

impl World {
    pub fn new(types: EntityTypes, step_length: Duration) -> Self {
        Self {
            types: Arc::new(types),
            slots: Vec::new(),
            free: Vec::new(),
            by_order: BTreeMap::new(),
            by_name: BTreeMap::new(),
            by_mover: BTreeMap::new(),
            from_map: Vec::new(),
            next_order: 0,
            step_length,
            steps: 0,
            paths: Paths::default(),
            textures: Vec::new(),
            players: Vec::new(),
            physics: None,
            sight: None,
            sounds: Vec::new(),
            effects: Vec::new(),
            bursts: Vec::new(),
            screens: Screens::default(),
            held: BTreeMap::new(),
            controls: BTreeMap::new(),
            holdings: BTreeSet::new(),
            actions: Vec::new(),
            messages: Messages::default(),
            talk: Talk::default(),
            music: Vec::new(),
            shines: BTreeMap::new(),
            strengths: BTreeMap::new(),
            lights: Lights::default(),
            ongoing: Ongoing::default(),
            doings: Vec::new(),
            falling: Falling::default(),
            projectiles: Projectiles::default(),
            ended: Vec::new(),
            blows: 0,
            lines: 0,
            asks: Vec::new(),
            kept: BTreeMap::new(),
            rules: BTreeMap::new(),
            broken: HashSet::new(),
            removed: HashMap::new(),
            happened: Happened::default(),
            ridden: None,
            activations: 0,
            failures: 0,
            left_out: 0,
            random: 0,
        }
    }

    pub fn types(&self) -> &EntityTypes {
        &self.types
    }

    /// The same, for whoever still needs them without the world.
    pub fn shared_types(&self) -> Arc<EntityTypes> {
        self.types.clone()
    }

    /// The new entity has no name and default properties. Its logic first runs
    /// on the next step, even when it is created during one.
    pub fn create(&mut self, type_name: &str) -> Result<EntityId, Error> {
        let type_index = self
            .types
            .position(type_name)
            .map_err(|_| Error::UnknownType(type_name.into()))?;
        if self.by_order.len() >= MAX_ENTITIES {
            return Err(Error::TooManyEntities);
        }
        let index = self.free.pop().unwrap_or_else(|| {
            self.slots.push(Slot::default());
            self.slots.len() as u32 - 1
        });
        let slot = &mut self.slots[index as usize];
        let id = EntityId {
            index,
            generation: slot.generation,
        };
        let entity_type = &self.types.list[type_index];
        slot.entity = Some(Entity {
            messages_heard: self.messages.count,
            said_heard: self.talk.count(),
            ..Entity::new(type_index, entity_type, self.next_order)
        });
        self.by_order.insert(self.next_order, id);
        self.next_order += 1;
        Ok(id)
    }

    /// Takes effect at once: an entity removed during a step doesn't run again.
    pub fn remove(&mut self, id: EntityId) -> Result<(), Error> {
        self.add_removed(id);
        self.set_name(id, "")?;
        let order = self.entity(id)?.order;
        self.by_order.remove(&order);
        self.music.retain(|(other, _)| *other != id);
        self.ongoing.areas.remove(&id);
        self.shines.remove(&id);
        self.strengths.remove(&id);
        if let Some(player) = self.controller(id) {
            self.end_control(player);
        }
        let slot = &mut self.slots[id.index as usize];
        let entity = slot.entity.take();
        // A slot that has used every generation is retired, so no id ever repeats.
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(id.index);
        }
        if let Some(entity) = entity
            && self.removed.len() < MAX_REMOVED
        {
            self.removed.insert(
                id,
                Removed {
                    type_index: entity.type_index,
                    user: entity.user,
                    values: entity.values,
                },
            );
        }
        Ok(())
    }

    /// Like `remove`, but players see and hear its shapes break into pieces.
    pub fn shatter(&mut self, id: EntityId) -> Result<(), Error> {
        self.remove(id)?;
        self.broken.insert(id);
        Ok(())
    }

    /// Like `shatter`, but only hides the shapes, so that they can come back.
    pub fn shatter_and_hide(&mut self, id: EntityId) -> Result<(), Error> {
        self.body_mut(id)?.hidden = true;
        self.broken.insert(id);
        Ok(())
    }

    /// What broke since the last step began.
    pub fn broken(&self) -> &HashSet<EntityId> {
        &self.broken
    }

    pub fn contains(&self, id: EntityId) -> bool {
        self.entity(id).is_ok()
    }

    /// How many entities there are.
    pub fn count(&self) -> usize {
        self.by_order.len()
    }

    /// Every entity, oldest first.
    pub fn ids(&self) -> impl Iterator<Item = EntityId> {
        self.by_order.values().copied()
    }

    /// Every entity that the map created, also if it was removed since: its position in the
    /// list for [`create_from_map`](Self::create_from_map), and its id.
    pub fn ids_from_map(&self) -> impl Iterator<Item = (usize, EntityId)> {
        self.from_map.iter().map(|one| (one.entity, one.id))
    }

    /// Every entity with this name, oldest first. An empty name finds nothing.
    pub fn find(&self, name: &str) -> impl Iterator<Item = EntityId> {
        self.by_name
            .get(name)
            .into_iter()
            .flat_map(|ids| ids.values().copied())
    }

    pub fn name(&self, id: EntityId) -> Result<&str, Error> {
        Ok(&self.entity(id)?.name)
    }

    /// An empty name removes it.
    pub fn set_name(&mut self, id: EntityId, name: &str) -> Result<(), Error> {
        let entity = entity_mut(&mut self.slots, id)?;
        if let Some(ids) = self.by_name.get_mut(&entity.name) {
            ids.remove(&entity.order);
            if ids.is_empty() {
                self.by_name.remove(&entity.name);
            }
        }
        entity.name = name.into();
        if !name.is_empty() {
            let ids = self.by_name.entry(name.into()).or_default();
            ids.insert(entity.order, id);
        }
        Ok(())
    }

    pub fn type_of(&self, id: EntityId) -> Result<&EntityType, Error> {
        Ok(&self.types.list[self.entity(id)?.type_index])
    }

    /// Reads a property as `bool`, `f64`, `&str`, `String`, `Vec3` or
    /// `Option<EntityId>`.
    pub fn get<'a, T>(&'a self, id: EntityId, property: &str) -> Result<T, Error>
    where
        T: TryFrom<&'a Value, Error = ()>,
    {
        let value = self.value(id, property)?;
        T::try_from(value).map_err(|()| Error::WrongKind {
            property: property.into(),
            holds: value.kind(),
        })
    }

    /// Reads a property whose kind is not known in advance.
    pub fn value(&self, id: EntityId, property: &str) -> Result<&Value, Error> {
        let entity = self.entity(id)?;
        let index = self.types.list[entity.type_index].index_of(property)?;
        Ok(&entity.values[index])
    }

    /// Every property with its current value.
    pub fn values(&self, id: EntityId) -> Result<impl Iterator<Item = (&str, &Value)>, Error> {
        let properties = self.type_of(id)?.properties().iter();
        let values = &self.entity(id)?.values;
        Ok(properties.map(|p| p.name.as_str()).zip(values))
    }

    /// Writes a property. It keeps its kind, and numbers must be finite.
    pub fn set(
        &mut self,
        id: EntityId,
        property: &str,
        value: impl Into<Value>,
    ) -> Result<(), Error> {
        let value = value.into();
        let entity = entity_mut(&mut self.slots, id)?;
        let index = self.types.list[entity.type_index].index_of(property)?;
        entity.write(index, property, value)
    }

    pub fn body(&self, id: EntityId) -> Result<&Body, Error> {
        self.entity(id)?.body.as_ref().ok_or(Error::NoBody(id))
    }

    pub fn body_mut(&mut self, id: EntityId) -> Result<&mut Body, Error> {
        let entity = entity_mut(&mut self.slots, id)?;
        entity.body.as_mut().ok_or(Error::NoBody(id))
    }

    /// Where the shapes of an entity are after the last step.
    pub fn pose(&self, id: EntityId) -> Result<Pose, Error> {
        Ok(self.body(id)?.motion.at(self.tick(), &self.paths))
    }

    /// The upright box around the shapes of an entity after the last step.
    pub fn bounds(&self, id: EntityId) -> Result<Bounds, Error> {
        Ok(self.pose(id)?.bounds(self.body(id)?.bounds))
    }

    /// The paths of the map, which things can follow.
    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// The program that makes the world from a map also gives it the paths, before
    /// [`create_from_map`](Self::create_from_map).
    pub fn set_paths(&mut self, paths: Paths) {
        self.paths = paths;
    }

    pub(crate) fn set_body(&mut self, id: EntityId, body: Option<Body>) -> Result<(), Error> {
        entity_mut(&mut self.slots, id)?.body = body;
        if let Some(body) = body {
            self.by_mover.insert(body.mover, id);
        }
        Ok(())
    }

    /// Runs the logic of every entity once, oldest first. The program calls
    /// this once per [`step_length`](Self::step_length) of game time.
    ///
    /// Logic may create and remove any entity, including its own. If it fails,
    /// the other entities still run. The first [`MAX_WARNINGS`] failures are
    /// logged, and then only how many more there were. Logic must not call
    /// `step` itself, which would never end. What flies moves after the logic.
    pub fn step(&mut self) {
        self.activations = 0;
        self.sounds.clear();
        self.effects.clear();
        self.bursts.clear();
        self.doings.clear();
        self.falling.begin_step();
        self.holdings.clear();
        self.broken.clear();
        self.removed.clear();
        self.happened.activated.clear();
        self.happened.failed.clear();
        self.happened.logged.clear();
        self.happened.removed.clear();
        self.ended.clear();
        self.blows = 0;
        self.lines = 0;
        self.ridden = Some(RefCell::default());
        let types = Arc::clone(&self.types);
        let ids: Vec<EntityId> = self.ids().collect();
        // One for all that follow each other and belong to the same module.
        let mut timing: Option<(&str, Timing)> = None;
        for id in ids {
            let Ok(entity) = entity_mut(&mut self.slots, id) else {
                continue;
            };
            entity.blocked |= entity.body.is_some_and(|body| body.blocked);
            let entity_type = &types.list[entity.type_index];
            let Some(logic) = &entity_type.logic else {
                continue;
            };
            let module = entity_type.module;
            if timing.as_ref().is_none_or(|(last, _)| *last != module) {
                // The last one has to end before the next one begins.
                drop(timing.take());
                timing = Some((module, measurements::time(module)));
            }
            let result = logic(self, id);
            let was_failing = match entity_mut(&mut self.slots, id) {
                Ok(entity) => std::mem::replace(&mut entity.failing, result.is_err()),
                Err(_) => false,
            };
            if let Err(error) = result
                && !was_failing
            {
                self.add_failure(id, error.to_string());
                self.failures += 1;
                if self.failures > MAX_WARNINGS {
                    continue;
                }
                tracing::warn!(entity = %id, entity_type = entity_type.name(), %error, "entity logic failed");
            }
        }
        drop(timing);
        self.line_up();
        self.ridden = None;
        self.fly();
        self.steps += 1;
        self.forget_lights();
        self.forget_ongoing();
        // Ever more rarely, so that failing again and again can't fill the log.
        let left_out = self.failures.saturating_sub(MAX_WARNINGS);
        if left_out > 2 * self.left_out {
            self.left_out = left_out;
            tracing::warn!(left_out, "entity logic failed more often than is logged");
        }
    }

    /// Everyone who plays, for logic to react to.
    pub fn players(&self) -> &[Player] {
        &self.players
    }

    /// The program that runs the world tells it this before each step.
    pub fn set_players(&mut self, players: Vec<Player>) {
        self.players = players;
        let players = &self.players;
        self.screens
            .keep(|id| players.iter().any(|player| player.id == id));
        let is_there = |id: &PlayerId| players.iter().any(|player| player.id == *id);
        self.held.retain(|id, _| is_there(id));
        self.controls.retain(|id, _| is_there(id));
        self.falling.keep(is_there);
        self.talk.keep(is_there);
    }

    /// Gives a player more speed, in metres per second. Returns whether they are
    /// still there.
    pub fn push_player(&mut self, id: PlayerId, by: Vec3) -> bool {
        let player = self.players.iter_mut().find(|player| player.id == id);
        let most = Vec3::splat(MAX_PUSH);
        player
            .map(|player| player.push = (player.push + by.clamp(-most, most)).clamp(-most, most))
            .is_some()
    }

    pub fn step_length(&self) -> Duration {
        self.step_length
    }

    /// Completed steps. Logic that waits should compare this, not the real clock.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// The completed steps as a [`Motion`](physics_api::Motion) counts them.
    pub fn tick(&self) -> u32 {
        self.steps as u32
    }

    /// Worlds with the same seed have the same random numbers.
    pub fn seed_random(&mut self, seed: u64) {
        self.random = seed;
    }

    /// Changes with every random number. Two worlds that are in the same state here get the
    /// same ones from now on.
    pub fn random_state(&self) -> u64 {
        self.random
    }

    /// A random number from 0 up to, but not including, 1. Good enough for a
    /// game, but not for secrets.
    pub fn random(&mut self) -> f64 {
        // SplitMix64.
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut n = self.random;
        n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        // As many bits as the number can hold.
        ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Every entity with this name among those created since `order`.
    pub(crate) fn find_since(&self, order: u64, name: &str) -> impl Iterator<Item = EntityId> {
        let ids = self.by_name.get(name).into_iter();
        ids.flat_map(move |ids| ids.range(order..).map(|(_, id)| *id))
    }

    pub(crate) fn set_activated(&mut self, id: EntityId, to: bool) -> Result<(), Error> {
        entity_mut(&mut self.slots, id)?.activated = to;
        Ok(())
    }

    pub(crate) fn entity_mut(&mut self, id: EntityId) -> Result<&mut Entity, Error> {
        entity_mut(&mut self.slots, id)
    }

    pub(crate) fn next_order(&self) -> u64 {
        self.next_order
    }

    pub(crate) fn removed(&self, id: EntityId) -> Option<&Removed> {
        self.removed.get(&id)
    }

    pub(crate) fn entity(&self, id: EntityId) -> Result<&Entity, Error> {
        self.slots
            .get(id.index as usize)
            .filter(|slot| slot.generation == id.generation)
            .and_then(|slot| slot.entity.as_ref())
            .ok_or_else(|| removed(id))
    }
}

/// Only made when it is needed: this runs for every property that logic reads, and
/// clearing an error away again takes longer than finding the entity.
fn removed(id: EntityId) -> Error {
    Error::Removed(id)
}

/// Borrows only the slots, so callers can use the rest of the world meanwhile.
fn entity_mut(slots: &mut [Slot], id: EntityId) -> Result<&mut Entity, Error> {
    slots
        .get_mut(id.index as usize)
        .filter(|slot| slot.generation == id.generation)
        .and_then(|slot| slot.entity.as_mut())
        .ok_or_else(|| removed(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_is_retired_when_its_generations_run_out() {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("item", "")).unwrap();
        let mut world = World::new(types, Duration::from_millis(10));
        let first = world.create("item").unwrap();
        world.remove(first).unwrap();
        world.slots[0].generation = u32::MAX;

        let last = world.create("item").unwrap();
        assert_eq!((last.index, last.generation), (0, u32::MAX));
        world.remove(last).unwrap();
        assert!(!world.contains(last));

        let next = world.create("item").unwrap();
        assert_eq!(next.index, 1);
        assert!(!world.contains(last));
    }
}
