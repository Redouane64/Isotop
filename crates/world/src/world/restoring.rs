// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets a new world go on from a saved game, whose map may have changed since.

use super::{Entity, FromMap, MAX_ENTITIES, MAX_PUSH, Slot, World};
use crate::control::is_near;
use crate::following::Spot;
use crate::light::Lights;
use crate::messages::{MAX_MESSAGES, Messages};
use crate::ongoing::Ongoing;
use crate::projectile::{FlightNews, MAX_WAITING, is_in_map};
use crate::screen::Screens;
use crate::strike::MAX_STRIKERS;
use crate::{
    Blow, Body, Carrier, Control, Detail, EntityId, Error, FlightHit, Flying, Follows, Free, Item,
    Light, LookLimits, MAX_FLASHES, MAX_LIGHTS, MAX_ONGOING, MAX_PROJECTILES, MAX_SOUND_AREAS,
    MAX_WARNINGS, Message, OngoingSound, Owner, Path, PlayerId, Projectile, ProjectileId,
    ScreenPlace, ScreenText, Shine, Shining, Sound, SoundArea, Sounding, Strength, Track, Value,
};
use glam::{Quat, Vec3};
use paths::Paths;
use physics_api::{Behind, Faces, Follow, Line, Motion, Pose, Tumble, Turn, Way};
use save_format::{self as file, Ref, Who};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::f32::consts::FRAC_PI_2;
use std::mem;

/// More than a year. Ticks have 32 bits, and calculations go beyond the present one.
const MAX_STEPS: u64 = 1 << 31;

/// Players in a save. More than any server has, and few enough to look through them for
/// each entity.
const MAX_SAVED_PLAYERS: usize = 256;

/// Of numbers that no motion has.
const BAD_MOTION: Error = Error::BadSave("a motion leads too far away");

/// Nobody ever gets this id, so logic sees that whoever it was has left.
const LEFT: PlayerId = PlayerId::from_bits(u64::MAX);

/// What [`World::restore_with`] has done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restored {
    /// What each of the players uses who came back.
    pub using: Vec<Option<EntityId>>,
    /// Something in the map or in the types of entities is not as it was, so the world is
    /// not quite what was saved.
    pub has_changed: bool,
}

impl World {
    /// Goes on from what [`save`](Self::save) returned. This world must be new: made with the
    /// same map or a later version of it, and without a step yet. Its physics and random
    /// numbers may be set before, and then the shapes are put in their places. If it fails,
    /// nothing changes.
    ///
    /// Entities of the map are recognized by their type and name, or without a name by
    /// everything that the map says about them. New ones start as the map says, and those
    /// that the map or the program no longer has are left out, as if they had been removed
    /// while playing. What was removed while playing stays gone. The log tells what differs.
    ///
    /// The state can come from a stranger.
    pub fn restore(&mut self, saved: &file::State) -> Result<(), Error> {
        self.restore_with(saved, &[], false).map(|_| ())
    }

    /// The same, but the first players of the save come back with these ids. The others
    /// have left. All of them have to be in [`set_players`](Self::set_players) before the
    /// next step. If the map `is_same`, its entities are recognized by their order.
    pub fn restore_with(
        &mut self,
        saved: &file::State,
        players: &[PlayerId],
        is_same: bool,
    ) -> Result<Restored, Error> {
        if saved.world.ticks > MAX_STEPS {
            return Err(Error::BadSave("it has too many steps"));
        }
        if saved.players.len() > MAX_SAVED_PLAYERS {
            return Err(Error::BadSave("it has too many players"));
        }
        let mut restorer = Restorer::new(self, saved, players, is_same)?;
        let new = restorer.world()?;
        let changes = restorer.changes;

        changes.report();
        self.steps = saved.world.ticks;
        self.random = saved.world.random;
        self.music = new.music;
        self.shines = new.shines;
        self.strengths = new.strengths;
        self.lights = new.lights;
        self.ongoing = new.ongoing;
        self.screens = new.screens;
        self.messages = new.messages;
        self.slots = new.slots;
        self.free = new.free;
        self.next_order = new.ids.len() as u64;
        self.by_order = (0..).zip(new.ids).collect();
        self.by_name = BTreeMap::new();
        let mut by_mover = BTreeMap::new();
        for (order, id) in &self.by_order {
            let Some(entity) = &self.slots[id.index as usize].entity else {
                continue;
            };
            if !entity.name.is_empty() {
                let ids = self.by_name.entry(entity.name.clone()).or_default();
                ids.insert(*order, *id);
            }
            if let Some(body) = &entity.body {
                by_mover.insert(body.mover, *id);
            }
        }
        let movers = mem::replace(&mut self.by_mover, by_mover);
        for (one, id) in self.from_map.iter_mut().zip(new.from_map) {
            one.id = id;
        }
        self.projectiles.list = new.flying;
        self.projectiles.next = saved.world.next_flight;
        self.line_up();
        self.place_movers(movers.into_keys());
        for (id, held) in new.held {
            self.hold(id, Some(held));
        }
        self.controls.extend(new.controls);
        Ok(Restored {
            using: new.using,
            has_changed: changes.total > 0,
        })
    }

    /// Tells the physics where the last step left these shapes.
    fn place_movers(&self, movers: impl Iterator<Item = usize>) {
        let Some(physics) = &self.physics else {
            return;
        };
        for mover in movers {
            let id = self.entity_of(mover);
            let id = id.filter(|id| self.body(*id).is_ok_and(|body| body.is_there));
            let pose = id.and_then(|id| self.pose(id).ok());
            let pose = pose.unwrap_or(Pose::GONE);
            physics.borrow_mut().place_mover(mover, pose);
        }
    }
}

/// Everything that changes in the world.
struct New {
    slots: Vec<Slot>,
    free: Vec<u32>,
    /// The oldest first.
    ids: Vec<EntityId>,
    /// As [`World::from_map`].
    from_map: Vec<EntityId>,
    music: Vec<(EntityId, Track)>,
    shines: BTreeMap<EntityId, Shine>,
    strengths: BTreeMap<EntityId, Strength>,
    lights: Lights,
    ongoing: Ongoing,
    screens: Screens,
    messages: Messages<Message>,
    flying: Vec<Flying>,
    held: Vec<(PlayerId, Item)>,
    controls: Vec<(PlayerId, Control)>,
    using: Vec<Option<EntityId>>,
}

/// What is not as it was when the game was saved.
#[derive(Default)]
struct Changes {
    /// The first of them.
    first: Vec<(&'static str, String)>,
    total: usize,
}

impl Changes {
    fn add(&mut self, what: &'static str, which: impl FnOnce() -> String) {
        self.total += 1;
        if self.first.len() < MAX_WARNINGS {
            self.first.push((what, which()));
        }
    }

    fn report(&self) {
        for (what, which) in &self.first {
            tracing::warn!(which, "{what}");
        }
        let left_out = self.total - self.first.len();
        if left_out > 0 {
            tracing::warn!(left_out, "more differs from the saved game");
        }
    }
}

/// How the log names an entity.
fn called(type_name: &str, name: &str) -> String {
    let short = |text: &str| text.chars().take(64).collect::<String>();
    match name.is_empty() {
        true => short(type_name),
        false => format!("{} {:?}", short(type_name), short(name)),
    }
}

/// A type of the save that there still is.
struct Kind {
    /// In `EntityTypes::list`.
    index: usize,
    /// Where the type has each property now, in the order of the saved values.
    properties: Vec<Option<usize>>,
}

/// What an entity of the save has to do with the map.
#[derive(Clone, Copy, PartialEq)]
enum Origin {
    /// It was made while playing.
    Game,
    /// It is this one of [`World::from_map`].
    Map(usize),
    /// The map no longer has it.
    Gone,
}

struct Restorer<'a> {
    world: &'a World,
    saved: &'a file::State,
    /// As in the save. `None` for those who don't come back.
    players: Vec<Option<PlayerId>>,
    kinds: Vec<Option<Kind>>,
    /// Of each entity of the save.
    origins: Vec<Origin>,
    /// For each one of [`World::from_map`], its number in the save.
    numbers: Vec<Option<Ref>>,
    /// The ids of what was removed while playing, by their numbers. They share one place.
    gone: HashMap<u32, EntityId>,
    /// The new ids of what the map has now, by those in the new world.
    renamed: HashMap<EntityId, EntityId>,
    /// Whether each entity of the save is there.
    is_there: Vec<bool>,
    /// Those with shapes, by their new ids.
    has_shapes: HashSet<EntityId>,
    changes: Changes,
}

/// The place in the map no longer exists, so this entity starts as the map says.
struct NoPath;

/// Something that can lead along a path: an error, or that there is no such path.
type OnPath<T> = Result<Result<T, NoPath>, Error>;

impl<'a> Restorer<'a> {
    fn new(
        world: &'a World,
        saved: &'a file::State,
        players: &[PlayerId],
        is_same: bool,
    ) -> Result<Self, Error> {
        if saved.entities.len() > MAX_ENTITIES || saved.map.entities.len() > MAX_ENTITIES {
            return Err(Error::TooManyEntities);
        }
        let mut changes = Changes::default();
        let kinds = saved.types.iter().map(|kind| {
            let Ok(index) = world.types.position(&kind.name) else {
                changes.add("the game no longer has a type of entities", || {
                    called(&kind.name, "")
                });
                return None;
            };
            let entity_type = &world.types.list[index];
            let properties = kind.properties.iter();
            let properties = properties.map(|name| {
                let place = entity_type.index_of(name).ok();
                if place.is_none() {
                    changes.add("a type of entities no longer has a property", || {
                        called(&kind.name, name)
                    });
                }
                place
            });
            Some(Kind {
                index,
                properties: properties.collect(),
            })
        });
        let kinds = kinds.collect();
        let ids = players
            .iter()
            .copied()
            .map(Some)
            .chain([None].repeat(saved.players.len().saturating_sub(players.len())));
        let mut restorer = Self {
            world,
            saved,
            players: ids.take(saved.players.len()).collect(),
            kinds,
            origins: vec![Origin::Game; saved.entities.len()],
            numbers: Vec::new(),
            gone: HashMap::new(),
            renamed: HashMap::new(),
            is_there: Vec::new(),
            has_shapes: HashSet::new(),
            changes,
        };
        restorer.compare_maps(is_same)?;
        restorer.number()?;
        Ok(restorer)
    }

    /// Finds out which entity of the map now is which of the map then.
    fn compare_maps(&mut self, is_same: bool) -> Result<(), Error> {
        let (then, now) = (&self.saved.map.entities, &self.world.from_map);
        let type_then = |one: &file::MapEntity| {
            let kind = self.saved.types.get(one.kind as usize);
            kind.ok_or(Error::BadSave("the type of an entity is missing"))
        };
        let type_now = |one: &FromMap| self.world.types.list[one.type_index].name();
        for one in then {
            type_then(one)?;
        }
        let mut pairs = then.iter().zip(now);
        let is_same = is_same
            && then.len() == now.len()
            && pairs.all(|(then, now)| type_then(then).is_ok_and(|t| t.name == type_now(now)));
        let found: Vec<Option<usize>> = if is_same {
            (0..now.len()).map(Some).collect()
        } else {
            let mut waiting: HashMap<(&str, &str, u64), VecDeque<usize>> = HashMap::new();
            for (place, one) in then.iter().enumerate() {
                let checksum = if one.name.is_empty() { one.checksum } else { 0 };
                let key = (type_then(one)?.name.as_str(), one.name.as_str(), checksum);
                waiting.entry(key).or_default().push_back(place);
            }
            let mut found = Vec::new();
            for one in now {
                let checksum = if one.name.is_empty() { one.checksum } else { 0 };
                let type_name = self.world.types.list[one.type_index].name();
                let same = waiting.get_mut(&(type_name, one.name.as_str(), checksum));
                found.push(same.and_then(VecDeque::pop_front));
            }
            found
        };

        let mut is_found = vec![None; then.len()];
        for (now, then) in found.iter().enumerate() {
            if let Some(then) = then {
                is_found[*then] = Some(now);
            }
        }
        let mut seen = HashSet::new();
        for (one, now) in then.iter().zip(&is_found) {
            if !seen.insert(one.entity) {
                return Err(Error::BadSave("two entities of its map are the same"));
            }
            let Some(origin) = self.origins.get_mut(one.entity.0 as usize) else {
                continue;
            };
            *origin = now.map_or(Origin::Gone, Origin::Map);
            if self.saved.entities[one.entity.0 as usize].kind != one.kind {
                return Err(Error::BadSave("an entity has another type than in its map"));
            }
        }
        for (one, now) in now.iter().zip(&found) {
            if now.is_none() {
                self.changes.add("the map has a new entity", || {
                    called(type_now(one), &one.name)
                });
            }
        }
        let numbers = found.iter().map(|place| Some(then[(*place)?].entity));
        self.numbers = numbers.collect();
        Ok(())
    }

    /// Gives every entity its new id. Those of the save get the place of their position,
    /// also if they are left out. After one place that all removed ones share, the new ones
    /// of the map follow.
    fn number(&mut self) -> Result<(), Error> {
        for (entity, origin) in self.saved.entities.iter().zip(&self.origins) {
            let kind = self.kinds.get(entity.kind as usize);
            let kind = kind.ok_or(Error::BadSave("the type of an entity is missing"))?;
            let type_name = &self.saved.types[entity.kind as usize].name;
            if *origin == Origin::Gone && kind.is_some() {
                self.changes.add("the map no longer has an entity", || {
                    called(type_name, &entity.name)
                });
            }
            self.is_there
                .push(kind.is_some() && *origin != Origin::Gone);
        }
        let there = self.is_there.iter().filter(|is_there| **is_there).count();
        let new = self
            .numbers
            .iter()
            .filter(|number| number.is_none())
            .count();
        if there + new > MAX_ENTITIES {
            return Err(Error::TooManyEntities);
        }
        let mut next = self.saved.entities.len() as u32 + 1;
        for place in 0..self.numbers.len() {
            let id = match self.numbers[place] {
                Some(number) => self.id(number),
                None => {
                    next += 1;
                    EntityId {
                        index: next - 1,
                        generation: 0,
                    }
                }
            };
            self.renamed.insert(self.world.from_map[place].id, id);
        }
        Ok(())
    }

    fn id(&mut self, number: Ref) -> EntityId {
        let count = self.saved.entities.len() as u32;
        if number.0 < count {
            return EntityId {
                index: number.0,
                generation: 0,
            };
        }
        let id = EntityId {
            index: count,
            generation: self.gone.len() as u32,
        };
        *self.gone.entry(number.0).or_insert(id)
    }

    /// `None` if it was removed or left out.
    fn there(&mut self, number: Ref) -> Option<EntityId> {
        let is_there = self.is_there.get(number.0 as usize);
        is_there
            .is_some_and(|is_there| *is_there)
            .then(|| self.id(number))
    }

    fn who(&self, who: Who) -> Result<PlayerId, Error> {
        let Who::Player(place) = who else {
            return Ok(LEFT);
        };
        let player = self.players.get(place as usize);
        let player = player.ok_or(Error::BadSave("it refers to an unknown player"))?;
        Ok(player.unwrap_or(LEFT))
    }

    fn maybe_who(&self, who: Option<Who>) -> Result<Option<PlayerId>, Error> {
        who.map(|who| self.who(who)).transpose()
    }

    /// Without those who have left.
    fn present(&self, players: &[Who]) -> Result<Vec<PlayerId>, Error> {
        let players = players.iter().map(|who| self.who(*who));
        let players = players.filter(|id| *id != Ok(LEFT));
        players.collect()
    }

    fn world(&mut self) -> Result<New, Error> {
        let saved = self.saved;
        let messages = self.messages()?;
        let using: Vec<_> = saved.players.iter().map(|player| player.uses).collect();
        let using: Vec<_> = (using.into_iter())
            .map(|used| used.and_then(|number| self.there(number)))
            .collect();

        let mut slots = Vec::new();
        let mut ids = Vec::new();
        for (place, entity) in saved.entities.iter().enumerate() {
            if !self.is_there[place] {
                slots.push(Slot {
                    generation: 1,
                    entity: None,
                });
                continue;
            }
            let id = self.id(Ref(place as u32));
            let mut restored = self.entity(entity, self.origins[place], messages.count)?;
            restored.order = ids.len() as u64;
            let mut users = using.iter().zip(&self.players);
            let (mut is_held, mut holders) = (false, 0);
            for (_, player) in users.by_ref().filter(|(used, _)| **used == Some(id)) {
                is_held = true;
                holders += u32::from(player.is_some());
            }
            restored.holders = holders;
            restored.released |= is_held && holders == 0;
            ids.push(id);
            slots.push(Slot {
                generation: 0,
                entity: Some(restored),
            });
        }
        // Known once everything else is read.
        let shared = slots.len();
        slots.push(Slot::default());
        for place in 0..self.numbers.len() {
            if self.numbers[place].is_some() {
                continue;
            }
            let mut entity = self.fresh(place);
            entity.order = ids.len() as u64;
            entity.messages_heard = messages.count;
            ids.push(EntityId {
                index: slots.len() as u32,
                generation: 0,
            });
            slots.push(Slot {
                generation: 0,
                entity: Some(entity),
            });
        }
        let with_shapes = ids.iter().filter(|id| {
            let entity = &slots[id.index as usize].entity;
            entity.as_ref().is_some_and(|entity| entity.body.is_some())
        });
        self.has_shapes = with_shapes.copied().collect();

        let wrong_name = |_| Error::BadSave("the name of its music is wrong");
        let (mut music, mut playing) = (Vec::new(), HashSet::new());
        for one in &saved.world.music {
            let track = Track::new(&one.track).map_err(wrong_name)?;
            let Some(id) = self.there(one.entity) else {
                continue;
            };
            if !playing.insert(id) {
                return Err(Error::BadSave("an entity plays its music twice"));
            }
            music.push((id, track));
        }
        let mut shines = BTreeMap::new();
        for one in &saved.world.shines {
            let wrong = |_| Error::BadSave("how its lights shine is wrong");
            let shine = Shine::new(&one.letters).map_err(wrong)?;
            if let Some(id) = self.there(one.entity) {
                shines.insert(id, shine);
            }
        }
        let mut strengths = BTreeMap::new();
        for one in &saved.world.strengths {
            let wrong = |_| Error::BadSave("how strong its forces are is wrong");
            let strength = Strength::new(one.from, one.to, one.start, one.ticks);
            let strength = strength.map_err(wrong)?;
            if let Some(id) = self.there(one.entity) {
                strengths.insert(id, strength);
            }
        }
        let lights = self.lights();
        let ongoing = self.sounds();
        let flying = self.flights()?;

        let mut screens = Screens::default();
        self.texts(&saved.world.texts.0, None, &mut screens);
        let (mut held, mut controls) = (Vec::new(), Vec::new());
        let mut controlled = HashSet::new();
        let mut back = Vec::new();
        for (place, player) in saved.players.iter().enumerate() {
            let wrong = |_| Error::BadSave("what a player holds is wrong");
            let holds = player.holds.as_deref().map(Item::new);
            let holds = holds.transpose().map_err(wrong)?;
            let control = player
                .controls
                .as_ref()
                .map(|control| self.control(control));
            let control = control.transpose()?.flatten();
            if control.is_some_and(|control| !controlled.insert(control.entity)) {
                return Err(Error::BadSave("two players control the same"));
            }
            let Some(id) = self.players[place] else {
                continue;
            };
            held.extend(holds.map(|item| (id, item)));
            controls.extend(control.map(|control| (id, control)));
            self.texts(&player.texts.0, Some(id), &mut screens);
            back.push(using[place]);
        }

        let from_map = self.world.from_map.iter();
        let from_map = from_map.map(|one| self.renamed[&one.id]).collect();
        slots[shared].generation = self.gone.len() as u32;
        let free = (0..).zip(&slots).filter(|(_, slot)| slot.entity.is_none());
        // The next new one gets the first.
        let free: Vec<u32> = free.map(|(index, _)| index).collect();
        let free = free.into_iter().rev().collect();
        Ok(New {
            slots,
            free,
            ids,
            from_map,
            music,
            shines,
            strengths,
            lights,
            ongoing,
            screens,
            messages,
            flying,
            held,
            controls,
            using: back,
        })
    }

    fn messages(&mut self) -> Result<Messages<Message>, Error> {
        const WRONG: Error = Error::BadSave("a message is wrong");
        let saved = self.saved;
        if saved.world.messages.len() > MAX_MESSAGES {
            return Err(Error::BadSave("it has too many messages"));
        }
        let mut last = VecDeque::new();
        for message in &saved.world.messages {
            let values = message.values.iter().map(|value| {
                Ok(match value {
                    file::Detail::Player(who) => Detail::Player(self.who(*who)?),
                    file::Detail::Value(value) => Detail::Value(self.value(value)),
                })
            });
            let values = values.collect::<Result<_, Error>>()?;
            last.push_back(Message::new(&message.name, values).map_err(|_| WRONG)?);
        }
        Ok(Messages {
            count: last.len() as u64,
            last,
        })
    }

    fn value(&mut self, value: &file::Value) -> Value {
        match value {
            file::Value::Bool(value) => Value::Bool(*value),
            file::Value::Number(value) => Value::Number(*value),
            file::Value::Text(value) => Value::Text(value.clone()),
            file::Value::Vector(value) => Value::Vector((*value).into()),
            file::Value::Entity(number) => Value::Entity(number.map(|number| self.id(number))),
        }
    }

    /// An entity as the map says now.
    fn fresh(&self, place: usize) -> Entity {
        let id = self.world.from_map[place].id;
        let Ok(new) = self.world.entity(id) else {
            // Only in a world that is not new.
            let index = self.world.from_map[place].type_index;
            return Entity::new(index, &self.world.types.list[index], 0);
        };
        let entity_type = &self.world.types.list[new.type_index];
        let mut entity = Entity::new(new.type_index, entity_type, 0);
        entity.name = new.name.clone();
        entity.values = new.values.clone();
        for value in &mut entity.values {
            if let Value::Entity(id) = value {
                *id = id.and_then(|id| self.renamed.get(&id).copied());
            }
        }
        entity.body = new.body.map(|body| Body {
            follows: None,
            ..body
        });
        entity
    }

    fn entity(
        &mut self,
        saved: &file::Entity,
        origin: Origin,
        messages: u64,
    ) -> Result<Entity, Error> {
        let Some(kind) = &self.kinds[saved.kind as usize] else {
            return Err(Error::BadSave("the type of an entity is missing"));
        };
        let entity_type = &self.world.types.list[kind.index];
        let (index, places) = (kind.index, kind.properties.clone());
        if saved.values.len() != places.len() {
            return Err(Error::BadSave("an entity has too few or too many values"));
        }
        let heard = messages.checked_sub(saved.unheard.into());
        let heard = heard.ok_or(Error::BadSave("an entity waits for too many messages"))?;
        // What the save doesn't know is as the map says.
        let fresh = match origin {
            Origin::Map(place) => self.fresh(place),
            _ => Entity::new(index, entity_type, 0),
        };
        let mut body = fresh.body;
        if let Some(shapes) = &saved.shapes {
            if origin == Origin::Game {
                return Err(Error::BadSave("something has shapes that no map gave it"));
            }
            body = match body {
                Some(body) => match self.body(shapes, body)? {
                    Ok(body) => Some(body),
                    Err(NoPath) => {
                        let type_name = entity_type.name();
                        self.changes.add(
                            "the map lacks the path of an entity, which starts anew",
                            || called(type_name, &saved.name),
                        );
                        return Ok(Entity {
                            messages_heard: heard,
                            ..fresh
                        });
                    }
                },
                None => {
                    self.changes
                        .add("the map no longer has the shapes of an entity", || {
                            called(entity_type.name(), &saved.name)
                        });
                    None
                }
            };
        }
        let mut entity = Entity {
            body,
            name: saved.name.clone(),
            ..fresh
        };
        for (value, place) in saved.values.iter().zip(places) {
            let Some(place) = place else { continue };
            let property = &entity_type.properties()[place].name;
            let value = self.value(value);
            match entity.write(place, property, value) {
                Err(Error::WrongKind { .. }) => {
                    let what = "a property holds another kind of value now, so it starts anew";
                    self.changes.add(what, || {
                        format!("{property} of {}", called(entity_type.name(), &saved.name))
                    });
                }
                written => written?,
            }
        }
        entity.activated = saved.activated;
        entity.pressed = saved.pressed;
        entity.released = saved.released;
        entity.user = self.maybe_who(saved.user)?;
        entity.blocked = saved.blocked;
        entity.changed = saved.changed;
        entity.noticed.start = !saved.starts;
        let arrived = saved.arrived.as_ref();
        let arrived = arrived
            .map(|way| motion(way, &self.world.paths))
            .transpose()?;
        // What it arrived at on another path doesn't matter any more.
        entity.noticed.arrival = arrived.and_then(Result::ok);
        entity.noticed.touching = self.present(&saved.touching)?;
        entity.noticed.riding = self.present(&saved.riding)?;
        if saved.strikes.len() > MAX_STRIKERS {
            return Err(Error::BadSave("an entity was struck by too many players"));
        }
        for strike in &saved.strikes {
            if !(strike.strength >= 0.0 && strike.strength.is_finite()) {
                return Err(Error::BadSave("the strength of a blow is wrong"));
            }
            let by = self.maybe_who(strike.by)?;
            entity.strikes.push((by, strike.strength));
        }
        entity.messages_heard = heard;
        entity.blow = Blow {
            strength: saved.blow_strength,
            push: saved.blow_push.into(),
        };
        if !(entity.blow.strength >= 0.0 && entity.blow.push.length() <= 1.01 * MAX_PUSH) {
            return Err(Error::BadSave("what struck an entity is wrong"));
        }
        entity.flight_news = self.flight_news(saved)?;
        Ok(entity)
    }

    fn flight_news(&mut self, saved: &file::Entity) -> Result<FlightNews, Error> {
        const WRONG: Error = Error::BadSave("what flew for an entity is wrong");
        if saved.hits.len().max(saved.ends.len()) > MAX_WAITING {
            return Err(WRONG);
        }
        let mut news = FlightNews::default();
        for hit in &saved.hits {
            news.hits.push_back(FlightHit {
                flight: ProjectileId(hit.flight),
                place: hit.place.into(),
                entity: hit.entity.and_then(|number| self.there(number)),
                player: self.maybe_who(hit.player)?,
            });
        }
        let ends = saved.ends.iter();
        news.ends = ends
            .map(|end| (ProjectileId(end.flight), end.place.into()))
            .collect();
        let ended = news.ends.iter().map(|(_, place)| *place);
        let mut places = news.hits.iter().map(|hit| hit.place).chain(ended);
        places.all(is_in_map).then_some(news).ok_or(WRONG)
    }

    /// `body` is the one that the map gives it now.
    fn body(&mut self, saved: &file::Shapes, body: Body) -> OnPath<Body> {
        let paths = &self.world.paths;
        let Ok(motion) = motion(&saved.motion, paths)? else {
            return Ok(Err(NoPath));
        };
        let follows = match &saved.follows {
            None => None,
            Some(follows) => match self.follows(follows)? {
                Ok(follows) => Some(follows),
                Err(NoPath) => return Ok(Err(NoPath)),
            },
        };
        let free = saved.free.as_ref().map(|free| Free {
            velocity: free.velocity.into(),
            spin: free.spin.into(),
            floats: free.floats,
            rests: free.rests,
        });
        let speeds = free.iter().flat_map(|free| [free.velocity, free.spin]);
        let is_right = |speed: Vec3| speed.is_finite() && speed.abs().max_element() <= MAX_PUSH;
        if !{ speeds }.all(is_right) {
            return Err(BAD_MOTION);
        }
        Ok(Ok(Body {
            motion,
            jumped: saved.jumped,
            hidden: saved.hidden,
            is_there: saved.solid,
            blocked: saved.blocked,
            loose: saved.loose,
            carried_by: self.maybe_who(saved.carried_by)?,
            free,
            pressed: saved.pressed,
            follows,
            ..body
        }))
    }

    /// Without who is in front, which `World::line_up` finds out.
    fn follows(&mut self, saved: &file::Follows) -> OnPath<Follows> {
        let paths = &self.world.paths;
        let spot = match &saved.spot {
            None => None,
            Some(spot) => match on_path(paths, &spot.path, spot.home_path.as_deref()) {
                Ok((path, home_path)) => Some(Spot {
                    path,
                    home: spot.home,
                    home_path,
                    behind: spot.behind,
                }),
                Err(NoPath) => return Ok(Err(NoPath)),
            },
        };
        let behind = Behind {
            distance: spot.map_or(0.0, |spot| spot.behind),
            home: spot.map_or(0.0, |spot| spot.home),
            home_path: spot.map_or(0, |spot| spot.home_path),
            axles: saved.axles.unwrap_or(0.0),
            faces: Faces::default(),
        };
        if !(behind.is_possible() && saved.distance.is_finite()) {
            return Err(BAD_MOTION);
        }
        Ok(Ok(Follows {
            distance: saved.distance,
            axles: saved.axles,
            faces: saved.faces.map(faces),
            spot,
            ..Follows::new(self.id(saved.leader))
        }))
    }

    fn control(&mut self, saved: &file::Control) -> Result<Option<Control>, Error> {
        let control = Control {
            entity: self.id(saved.entity),
            camera: saved.camera.map(Vec3::from),
            limits: saved.limits.as_ref().map(|limits| LookLimits {
                yaw: limits.yaw,
                pitch: limits.pitch,
                aside: limits.aside,
                upward: limits.upward,
            }),
            before: saved.before,
        };
        let is_right = control.camera.is_none_or(is_near)
            && control.limits.is_none_or(|limits| limits.is_possible())
            && (control.before)
                .is_none_or(|[yaw, pitch]| yaw.is_finite() && pitch.abs() <= FRAC_PI_2);
        let wrong = Error::BadSave("how a player controls something is wrong");
        let control = is_right.then_some(control).ok_or(wrong)?;
        Ok(self.there(saved.entity).map(|_| control))
    }

    fn flights(&mut self) -> Result<Vec<Flying>, Error> {
        let saved = &self.saved.world;
        let numbers = saved.flights.iter().map(|flight| flight.number);
        if saved.flights.len() > MAX_PROJECTILES
            || !numbers
                .chain([saved.next_flight])
                .is_sorted_by(|a, b| a < b)
        {
            return Err(Error::BadSave("the numbers of what flies are wrong"));
        }
        let flights = saved.flights.iter();
        flights.map(|flight| self.flight(flight)).collect()
    }

    fn flight(&mut self, saved: &file::Flight) -> Result<Flying, Error> {
        const WRONG: Error = Error::BadSave("something that flies is wrong");
        let flying = Flying {
            id: ProjectileId(saved.number),
            launch: Projectile {
                model: Item::new(&saved.model).map_err(|_| WRONG)?,
                position: saved.position.into(),
                velocity: saved.velocity.into(),
                by: self.maybe_who(saved.by)?,
                owner: saved.owner.and_then(|number| self.there(number)),
                falls: saved.falls,
                bounces: saved.bounces,
                after_ticks: saved.after_ticks,
            },
            path: Path {
                from: saved.from.into(),
                velocity: saved.from_velocity.into(),
                fall: saved.fall,
                start: saved.start,
                part: saved.part,
            },
            since: saved.since,
            rests: saved.rests,
        };
        flying.launch.check().map_err(|_| WRONG)?;
        let (path, now) = (&flying.path, self.saved.world.ticks as u32);
        // The time is limited too, so no place gets out of the reach of numbers.
        let is_right = is_in_map(path.from)
            && path.velocity.length() <= MAX_PUSH
            && (0.0..=1.0).contains(&path.fall)
            && (flying.since..=now).contains(&path.start)
            && now - flying.since <= self.world.longest_flight();
        is_right.then_some(flying).ok_or(WRONG)
    }

    /// Without one of these, the game can go on.
    fn leave_out(&mut self, what: &'static str) {
        self.changes.add(
            "a part of the saved game is wrong, so it is left out",
            || what.into(),
        );
    }

    fn texts(&mut self, saved: &[file::Text], player: Option<PlayerId>, screens: &mut Screens) {
        for text in saved.iter().take(ScreenPlace::ALL.len()) {
            match ScreenText::new(&text.text) {
                Ok(new) => {
                    screens.0.insert((player, screen_place(text.place)), new);
                }
                Err(_) => self.leave_out("a text on the screen"),
            }
        }
    }

    /// Who has a light or a sound, and what moves it. `None` if one of them is not there.
    fn carried(
        &mut self,
        owner: &file::Owner,
        carrier: &file::Carrier,
    ) -> Result<Option<(Owner, Carrier)>, Error> {
        let owner = match owner {
            file::Owner::Player(who) => match self.who(*who)? {
                LEFT => return Ok(None),
                id => Owner::Player(id),
            },
            file::Owner::Entity(number) => match self.there(*number) {
                Some(id) => Owner::Entity(id),
                None => return Ok(None),
            },
        };
        let carrier = match carrier {
            file::Carrier::Player(who) => match self.who(*who)? {
                LEFT => return Ok(None),
                id => Carrier::Player(id),
            },
            file::Carrier::Entity(number) => match self.there(*number) {
                Some(id) if self.has_shapes.contains(&id) => Carrier::Entity(id),
                _ => return Ok(None),
            },
            file::Carrier::Place(place) => {
                let place = Vec3::from(*place);
                if !place.abs().cmple(Vec3::splat(Sound::MAX_PLACE)).all() {
                    return Err(Error::BadSave("a place is outside of any map"));
                }
                Carrier::Place(place)
            }
        };
        Ok(Some((owner, carrier)))
    }

    fn lights(&mut self) -> Lights {
        let mut lights = Lights::default();
        for saved in &self.saved.world.lights.0 {
            match self.light(saved) {
                Ok(Some((owner, shining)))
                    if lights.steady.len() < MAX_LIGHTS - MAX_FLASHES
                        && !lights.steady.contains_key(&owner) =>
                {
                    lights.steady.insert(owner, shining);
                }
                Ok(None) => {}
                _ => self.leave_out("a moving light"),
            }
        }
        lights
    }

    fn light(&mut self, saved: &file::Light) -> Result<Option<(Owner, Shining)>, Error> {
        let wrong = |_| Error::BadSave("a moving light is wrong");
        if u64::from(saved.since) > self.saved.world.ticks {
            return Err(Error::BadSave("a moving light is wrong"));
        }
        let light = Light::new(saved.color, saved.brightness, saved.radius);
        let mut light = (light.and_then(|light| light.at(saved.offset.into()))).map_err(wrong)?;
        if let Some(beam) = &saved.beam {
            let spot = light.spot(beam.angle, beam.direction.into());
            light = spot.map_err(wrong)?;
        }
        let carried = self.carried(&saved.owner, &saved.carrier)?;
        Ok(carried.map(|(owner, carrier)| {
            let shining = Shining {
                light,
                carrier,
                since: saved.since,
                fades: None,
            };
            (owner, shining)
        }))
    }

    /// They get new numbers, which nobody knows yet.
    fn sounds(&mut self) -> Ongoing {
        let mut ongoing = Ongoing::default();
        for saved in &self.saved.world.sounds.0 {
            let (range, volume) = (saved.range, saved.volume);
            let sound = OngoingSound::new(&saved.name, range, volume, saved.fade);
            let carried = self.carried(&saved.owner, &saved.carrier);
            match (sound, carried) {
                (Ok(sound), Ok(Some((owner, carrier))))
                    if ongoing.sounds.len() < MAX_ONGOING
                        && !ongoing.sounds.contains_key(&owner) =>
                {
                    let sounding = Sounding {
                        number: ongoing.next(),
                        sound,
                        carrier,
                    };
                    ongoing.sounds.insert(owner, sounding);
                }
                (Ok(_), Ok(None)) => {}
                _ => self.leave_out("a sound that goes on"),
            }
        }
        for saved in &self.saved.world.areas.0 {
            let corners = saved.corners.map(Vec3::from);
            let sound = saved.sound.as_deref();
            let area = SoundArea::new(corners, sound, saved.volume, saved.echo, saved.fade);
            match (area, self.there(saved.entity)) {
                (Ok(area), Some(id))
                    if ongoing.areas.len() < MAX_SOUND_AREAS
                        && !ongoing.areas.contains_key(&id) =>
                {
                    let number = ongoing.next();
                    ongoing.areas.insert(id, (number, area));
                }
                (Ok(_), None) => {}
                _ => self.leave_out("an area with a sound"),
            }
        }
        ongoing
    }
}

fn screen_place(place: file::ScreenPlace) -> ScreenPlace {
    match place {
        file::ScreenPlace::TopLeft => ScreenPlace::TopLeft,
        file::ScreenPlace::Top => ScreenPlace::Top,
        file::ScreenPlace::TopRight => ScreenPlace::TopRight,
        file::ScreenPlace::BottomLeft => ScreenPlace::BottomLeft,
        file::ScreenPlace::Bottom => ScreenPlace::Bottom,
        file::ScreenPlace::BottomRight => ScreenPlace::BottomRight,
    }
}

fn faces(faces: file::Faces) -> Faces {
    match faces {
        file::Faces::Nowhere => Faces::Nowhere,
        file::Faces::Sides => Faces::Sides,
        file::Faces::Everywhere => Faces::Everywhere,
    }
}

/// The numbers of the path that something is on, and of the one that it was on first.
fn on_path(paths: &Paths, now: &str, first: Option<&str>) -> Result<(u16, u16), NoPath> {
    let (now, _) = paths.find(now).ok_or(NoPath)?;
    match first {
        None => Ok((now, now)),
        Some(first) => Ok((now, paths.find(first).ok_or(NoPath)?.0)),
    }
}

fn pose(pose: &file::Pose) -> Result<Pose, Error> {
    let turn = Quat::from_array(pose.turn);
    Pose::new(pose.place.into(), turn, pose.pivot.into()).ok_or(BAD_MOTION)
}

/// `paths` are those of the map.
fn motion(saved: &file::Motion, paths: &Paths) -> OnPath<Motion> {
    let way = match saved {
        file::Motion::Still(still) => Way::Still(pose(still)?),
        file::Motion::Line(line) => Way::Line(Line {
            from: pose(&line.from)?,
            to: line.to.into(),
            start: line.start,
            ticks: line.ticks,
        }),
        file::Motion::Turn(turn) => Way::Turn(Turn {
            base: pose(&turn.base)?,
            axis: turn.axis.into(),
            from: turn.from,
            to: turn.to,
            start: turn.start,
            speed: turn.speed,
        }),
        file::Motion::Follow(follow) => {
            let found = on_path(paths, &follow.path, follow.home_path.as_deref());
            let Ok((path, home_path)) = found else {
                return Ok(Err(NoPath));
            };
            Way::Follow(Follow {
                path,
                home: follow.home,
                home_path,
                from: follow.from,
                to: follow.to,
                start: follow.start,
                enter: follow.enter,
                speed: follow.speed,
                gain: follow.gain,
                axles: follow.axles,
                faces: faces(follow.faces),
            })
        }
        file::Motion::Tumble(tumble) => Way::Tumble(Tumble {
            from: pose(&tumble.from)?,
            to: tumble.to.into(),
            turn: Quat::from_array(tumble.turn),
            start: tumble.start,
            ticks: tumble.ticks,
        }),
        file::Motion::Broken(broken) => Way::Broken {
            pose: pose(&broken.pose)?,
            tick: broken.tick,
        },
    };
    Motion::checked(way).map(Ok).ok_or(BAD_MOTION)
}
