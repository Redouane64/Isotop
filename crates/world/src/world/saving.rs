// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The state of a world as bytes. Every number is little-endian, and a text or a
//! list begins with its length.

use super::{Entity, MAX_ENTITIES, MAX_PUSH, Slot, World};
use crate::control::is_near;
use crate::following::Spot;
use crate::light::Lights;
use crate::messages::{MAX_MESSAGES, Messages};
use crate::ongoing::Ongoing;
use crate::projectile::{FlightNews, MAX_WAITING, is_in_map};
use crate::strike::MAX_STRIKERS;
use crate::{
    Blow, Body, Carrier, Control, Detail, EntityId, Error, FlightHit, Flying, Follows, Free, Item,
    Light, LookLimits, MAX_FLASHES, MAX_LIGHTS, MAX_ONGOING, MAX_PROJECTILES, MAX_SOUND_AREAS,
    Message, OngoingSound, Owner, Path, PlayerId, Projectile, ProjectileId, ScreenPlace,
    ScreenText, Shine, Shining, Sound, SoundArea, Sounding, Strength, Track, Value,
};
use glam::{Quat, Vec3};
use paths::Paths;
use physics_api::{Behind, Faces, Follow, Line, Motion, Pose, Tumble, Turn, Way};
use std::collections::{BTreeMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::mem;

const VERSION: u32 = 13;

/// More than a year. Ticks have 32 bits, and calculations go beyond the present one.
const MAX_STEPS: u64 = 1 << 31;

/// Players in a save. More than any server has, and few enough to look through them for
/// each entity.
const MAX_SAVED_PLAYERS: usize = 256;

/// Of numbers that no motion has.
const BAD_MOTION: Error = Error::BadSave("a motion leads too far away");

/// Nobody ever gets this id, so logic sees that whoever it was has left.
const LEFT: PlayerId = PlayerId::from_bits(u64::MAX);

impl World {
    /// Everything that the world needs to go on later, for [`restore`](Self::restore).
    /// Call it between steps.
    ///
    /// Left out is what only counts for one step, such as sounds that are heard once, flashes, the lights and sounds of
    /// what flies, what [`keep`](Self::keep) keeps, and everything about players. To the entities they
    /// have left: they let go of what they used and carried. Who has [fallen](Self::fallen) is
    /// up to the program that runs the world.
    pub fn save(&self) -> Vec<u8> {
        self.save_with(&[])
    }

    /// The same, but these players stay. Each comes with what
    /// they use: what they have pressed and not released.
    pub fn save_with(&self, players: &[(PlayerId, Option<EntityId>)]) -> Vec<u8> {
        let mut w = Writer {
            bytes: Vec::new(),
            players: players.iter().map(|(id, _)| *id).collect(),
        };
        w.u32(VERSION);
        w.count(players.len());
        for (id, using) in players {
            let using = using.filter(|id| self.contains(*id));
            w.option(using, |w, id| w.u64(id.to_bits()));
            w.option(self.held(*id), |w, item| w.text(item.name()));
            w.option(self.controlled(*id), Writer::control);
            w.screen(self, Some(*id));
        }
        w.u64(self.steps);
        w.u64(self.random);
        w.count(self.music.len());
        for (id, track) in &self.music {
            w.u64(id.to_bits());
            w.text(track.name());
        }
        w.count(self.shines.len());
        for (id, shine) in &self.shines {
            w.u64(id.to_bits());
            w.text(shine.letters());
        }
        w.count(self.strengths.len());
        for (id, strength) in &self.strengths {
            w.u64(id.to_bits());
            w.f32(strength.from());
            w.f32(strength.to());
            w.u32(strength.start());
            w.u32(strength.ticks().into());
        }
        let stays = |w: &Writer, owner: Owner, carrier: Carrier| {
            let is_carried = match carrier {
                Carrier::Place(_) => true,
                Carrier::Player(id) => w.position(id).is_some(),
                Carrier::Entity(id) => self.body(id).is_ok(),
                Carrier::Flight(_) => false,
            };
            is_carried
                && match owner {
                    Owner::Player(id) => w.position(id).is_some(),
                    Owner::Entity(id) => self.contains(id),
                    Owner::Flight(_) => false,
                }
        };
        let steady = self.lights.steady.iter();
        let lights: Vec<_> = steady
            .filter(|(owner, shining)| stays(&w, **owner, shining.carrier))
            .collect();
        w.count(lights.len());
        for (owner, shining) in lights {
            w.carried_light(*owner, shining);
        }
        let sounds = self.ongoing.sounds.iter();
        let sounds: Vec<_> = sounds
            .filter(|(owner, sounding)| stays(&w, **owner, sounding.carrier))
            .collect();
        w.count(sounds.len());
        for (owner, sounding) in sounds {
            w.carried(*owner, sounding.carrier);
            w.ongoing_sound(&sounding.sound);
        }
        w.count(self.ongoing.areas.len());
        for (id, (_, area)) in &self.ongoing.areas {
            w.u64(id.to_bits());
            w.sound_area(area);
        }
        w.screen(self, None);
        let entities = || {
            self.ids()
                .filter_map(|id| Some((id, self.entity(id).ok()?)))
        };
        let waiting = |entity: &Entity| self.messages.waiting(entity.messages_heard);
        // Without logic, nobody hears them.
        let listeners =
            entities().filter(|(_, entity)| self.types.list[entity.type_index].logic.is_some());
        let messages = listeners.map(|(_, entity)| waiting(entity)).max();
        let messages = messages.unwrap_or(0);
        w.count(messages);
        let heard_by_all = self.messages.last.len() - messages;
        for message in self.messages.last.iter().skip(heard_by_all) {
            w.message(message, &self.slots);
        }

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
                w.value_in(value, &self.slots);
            }
            w.bool(entity.activated);
            w.bool(entity.pressed);
            let is_held = players.iter().any(|(_, using)| *using == Some(id));
            w.bool(entity.released || entity.holders > 0 && !is_held);
            w.player(entity.user);
            w.bool(entity.blocked);
            w.bool(entity.changed);
            w.bool(entity.noticed.start);
            w.option(entity.noticed.arrival, Writer::motion);
            w.present(&entity.noticed.touching);
            w.present(&entity.noticed.riding);
            w.count(entity.strikes.len());
            for (by, strength) in &entity.strikes {
                w.player(*by);
                w.f32(strength.min(f32::MAX));
            }
            w.count(waiting(entity).min(messages));
            w.f32(entity.blow.strength);
            w.vec3(entity.blow.push);
            w.option(entity.body.as_ref(), Writer::body);
            let follows = entity.body.and_then(|body| body.follows);
            let follows = follows.filter(|follows| was_given(&self.slots, follows.leader));
            w.option(follows, Writer::follows);
            let news = &entity.flight_news;
            w.count(news.hits.len());
            for hit in &news.hits {
                w.u32(hit.flight.0);
                w.vec3(hit.place);
                w.entity(hit.entity.filter(|id| self.contains(*id)));
                w.player(hit.player);
            }
            w.count(news.ends.len());
            for (flight, place) in &news.ends {
                w.u32(flight.0);
                w.vec3(*place);
            }
        }
        w.u32(self.projectiles.next);
        w.count(self.projectiles.list.len());
        for flying in &self.projectiles.list {
            w.flying(flying);
            w.entity(flying.launch.owner.filter(|id| self.contains(*id)));
        }
        w.bytes
    }

    /// Goes on from what [`save`](Self::save) returned. This world must be new: made
    /// with the same map, and without a step yet. Its physics and random numbers may
    /// be set before, and then the shapes are put in their places. If it fails, nothing
    /// changes.
    ///
    /// The types may have changed a little: properties that a type no longer has are
    /// ignored, and new ones get their default. The bytes can come from a stranger.
    pub fn restore(&mut self, saved: &[u8]) -> Result<(), Error> {
        self.restore_with(saved, &[]).map(|_| ())
    }

    /// The same, but the first players of the save come back with these ids. The others
    /// have left. Returns what each of the first uses. All of them have to be in
    /// [`set_players`](Self::set_players) before the next step.
    pub fn restore_with(
        &mut self,
        saved: &[u8],
        players: &[PlayerId],
    ) -> Result<Vec<Option<EntityId>>, Error> {
        let mut r = Reader {
            bytes: saved,
            players: Vec::new(),
        };
        if r.u32()? != VERSION {
            return Err(Error::BadSave("it is from another version"));
        }
        let mut ids = players.iter().copied();
        let mut left = MAX_SAVED_PLAYERS;
        let known = r.list(|r| {
            let fewer = left.checked_sub(1);
            left = fewer.ok_or(Error::BadSave("it has too many players"))?;
            Ok(SavedPlayer {
                id: ids.next(),
                using: r.option(|r| Ok(EntityId::from_bits(r.u64()?)))?,
                held: r.option(|r| {
                    let wrong = |_| Error::BadSave("what a player holds is wrong");
                    Item::new(r.text()?).map_err(wrong)
                })?,
                control: r.option(Reader::control)?,
                screen: r.screen()?,
            })
        })?;
        r.players = known.iter().map(|player| player.id).collect();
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
        let shines = r.list(|r| {
            let id = EntityId::from_bits(r.u64()?);
            let shine = Shine::new(r.text()?);
            let wrong = |_| Error::BadSave("how its lights shine is wrong");
            Ok((id, shine.map_err(wrong)?))
        })?;
        let strengths = r.list(|r| {
            let id = EntityId::from_bits(r.u64()?);
            let wrong = || Error::BadSave("how strong its forces are is wrong");
            let (from, to, start) = (r.f32()?, r.f32()?, r.u32()?);
            let ticks = u16::try_from(r.u32()?).map_err(|_| wrong())?;
            let strength = Strength::new(from, to, start, ticks);
            Ok((id, strength.map_err(|_| wrong())?))
        })?;
        let too_many = Error::BadSave("it has too many moving lights");
        let most = MAX_LIGHTS - MAX_FLASHES;
        let lights = r.short_list(most, too_many, |r| r.carried_light(steps as u32))?;
        let too_many = Error::BadSave("it has too many sounds that go on");
        let sounds = r.short_list(MAX_ONGOING, too_many, Reader::ongoing)?;
        let too_many = Error::BadSave("it has too many areas with a sound");
        let areas = r.short_list(MAX_SOUND_AREAS, too_many, |r| {
            Ok((EntityId::from_bits(r.u64()?), r.sound_area()?))
        })?;
        let texts = r.screen()?;
        let too_many = Error::BadSave("it has too many messages");
        let messages = r.short_list(MAX_MESSAGES, too_many, Reader::message)?;

        let types = r.list(|r| self.read_type(r))?;
        let count = r.u32()? as usize;
        // Before they take far more memory than the save.
        if count > MAX_ENTITIES {
            return Err(Error::TooManyEntities);
        }
        let mut slots = (0..count)
            .map(|_| {
                Ok(Slot {
                    generation: r.u32()?,
                    entity: None,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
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
            let mut entity = self.read_entity(&mut r, &types, order)?;
            let heard = (messages.len() as u64).checked_sub(entity.messages_heard);
            entity.messages_heard =
                heard.ok_or(Error::BadSave("an entity waits for too many messages"))?;
            let mut users = known.iter().filter(|player| player.using == Some(id));
            let is_held = users.clone().next().is_some();
            entity.holders = users.by_ref().filter(|p| p.id.is_some()).count() as u32;
            entity.released |= is_held && entity.holders == 0;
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
        let next_projectile = r.u32()?;
        let flying = r.list(|r| self.read_flying(r, steps as u32))?;
        let ids = flying.iter().map(|flying| flying.id.0);
        if flying.len() > MAX_PROJECTILES
            || !ids.chain([next_projectile]).is_sorted_by(|a, b| a < b)
        {
            return Err(Error::BadSave("the numbers of what flies are wrong"));
        }
        if !r.bytes.is_empty() {
            return Err(Error::BadSave("something follows after its end"));
        }
        let entities = slots.iter().flat_map(|slot| &slot.entity);
        let mut named = entities.flat_map(|entity| {
            let values = entity.values.iter().filter_map(|value| match value {
                Value::Entity(id) => *id,
                _ => None,
            });
            let hits = entity.flight_news.hits.iter();
            let follows = entity.body.and_then(|body| body.follows);
            let leader = follows.map(|follows| follows.leader);
            let hits = hits.filter_map(|hit| hit.entity);
            values.chain(hits).chain(leader)
        });
        let told = messages.iter().flat_map(Message::values);
        let mut told = told.filter_map(|value| match value {
            Detail::Value(Value::Entity(id)) => *id,
            _ => None,
        });
        let mut owners = flying.iter().filter_map(|flying| flying.launch.owner);
        let was_given = |id| was_given(&slots, id);
        if !named.all(was_given) || !told.all(was_given) || !owners.all(was_given) {
            return Err(Error::BadSave("it refers to an entity that never existed"));
        }

        let is_there = |id: EntityId| {
            let slot = slots.get(id.index as usize);
            slot.is_some_and(|slot| slot.generation == id.generation && slot.entity.is_some())
        };
        if !known.iter().flat_map(|p| p.using).all(is_there) {
            return Err(Error::BadSave("a player uses an entity that is not there"));
        }
        let mut controlled = HashSet::new();
        let mut controls = known.iter().flat_map(|player| player.control);
        if !controls.all(|c| is_there(c.entity) && controlled.insert(c.entity)) {
            return Err(Error::BadSave("what a player controls is wrong"));
        }
        let mut playing = HashSet::new();
        if !(music.iter()).all(|(id, _)| is_there(*id) && playing.insert(*id)) {
            return Err(Error::BadSave("the entity that plays its music is wrong"));
        }
        let mut shining = HashSet::new();
        if !(shines.iter()).all(|(id, _)| is_there(*id) && shining.insert(*id)) {
            return Err(Error::BadSave("the entity of its lights is wrong"));
        }
        let mut switching = HashSet::new();
        if !(strengths.iter()).all(|(id, _)| is_there(*id) && switching.insert(*id)) {
            return Err(Error::BadSave("the entity of its forces is wrong"));
        }
        let has_body = |id: EntityId| {
            let slot = slots.get(id.index as usize).filter(|_| is_there(id));
            slot.is_some_and(|slot| slot.entity.as_ref().is_some_and(|e| e.body.is_some()))
        };
        let has_left =
            |owner, carrier| owner == Owner::Player(LEFT) || carrier == Carrier::Player(LEFT);
        let is_right = |owner, carrier| {
            let is_carried = match carrier {
                Carrier::Entity(id) => has_body(id),
                _ => true,
            };
            is_carried
                && match owner {
                    Owner::Entity(id) => is_there(id),
                    _ => true,
                }
        };
        let mut steady = BTreeMap::new();
        for (owner, shining) in lights {
            if has_left(owner, shining.carrier) {
                continue;
            }
            if !is_right(owner, shining.carrier) || steady.insert(owner, shining).is_some() {
                return Err(Error::BadSave("what has a moving light is wrong"));
            }
        }
        // They get new numbers, which nobody knows yet.
        let mut ongoing = Ongoing::default();
        for (owner, carrier, sound) in sounds {
            if has_left(owner, carrier) {
                continue;
            }
            let sounding = Sounding {
                number: ongoing.next(),
                sound,
                carrier,
            };
            if !is_right(owner, carrier) || ongoing.sounds.insert(owner, sounding).is_some() {
                return Err(Error::BadSave("what has a sound that goes on is wrong"));
            }
        }
        for (id, area) in areas {
            let numbered = (ongoing.next(), area);
            if !is_there(id) || ongoing.areas.insert(id, numbered).is_some() {
                return Err(Error::BadSave(
                    "the entity of an area with a sound is wrong",
                ));
            }
        }

        self.steps = steps;
        self.random = random;
        self.music = music;
        self.shines = shines.into_iter().collect();
        self.strengths = strengths.into_iter().collect();
        self.lights = Lights {
            steady,
            ..Lights::default()
        };
        self.ongoing = ongoing;
        self.screens.0 = screen_of(None, texts);
        self.messages = Messages {
            count: messages.len() as u64,
            last: messages.into(),
        };
        self.slots = slots;
        self.free = free;
        self.by_order = by_order;
        self.by_name = by_name;
        let movers = mem::replace(&mut self.by_mover, by_mover);
        self.next_order = count.into();
        self.projectiles.list = flying;
        self.projectiles.next = next_projectile;
        self.line_up();
        self.place_movers(movers.into_keys());
        let mut using = Vec::new();
        for player in known {
            let Some(id) = player.id else { break };
            self.hold(id, player.held);
            if let Some(control) = player.control {
                self.controls.insert(id, control);
            }
            self.screens.0.extend(screen_of(Some(id), player.screen));
            using.push(player.using);
        }
        Ok(using)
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
        entity.user = r.player()?;
        entity.blocked = r.bool()?;
        entity.changed = r.bool()?;
        entity.noticed.start = r.bool()?;
        entity.noticed.arrival = r.option(|r| r.motion(&self.paths))?;
        entity.noticed.touching = r.present()?;
        entity.noticed.riding = r.present()?;
        let too_many = Error::BadSave("an entity was struck by too many players");
        let strike = |r: &mut Reader| Ok((r.player()?, r.strength()?));
        entity.strikes = r.short_list(MAX_STRIKERS, too_many, strike)?;
        // Until the caller turns it around.
        entity.messages_heard = r.u32()?.into();
        entity.blow = Blow {
            strength: r.f32()?,
            push: r.vec3()?,
        };
        if !(entity.blow.strength >= 0.0 && entity.blow.push.length() <= 1.01 * MAX_PUSH) {
            return Err(Error::BadSave("what struck an entity is wrong"));
        }
        entity.body = r.option(|r| self.read_body(r))?;
        let follows = r.option(|r| r.follows(&self.paths))?;
        match &mut entity.body {
            Some(body) => body.follows = follows,
            None if follows.is_some() => {
                return Err(Error::BadSave("something without shapes follows another"));
            }
            None => {}
        }
        entity.flight_news = read_flight_news(r)?;
        Ok(entity)
    }

    /// `now` is the tick of the save.
    fn read_flying(&self, r: &mut Reader, now: u32) -> Result<Flying, Error> {
        const WRONG: Error = Error::BadSave("something that flies is wrong");
        let mut flying = Flying {
            id: ProjectileId(r.u32()?),
            launch: Projectile {
                model: Item::new(r.text()?).map_err(|_| WRONG)?,
                position: r.vec3()?,
                velocity: r.vec3()?,
                by: r.player()?,
                owner: None,
                falls: r.bool()?,
                bounces: r.bool()?,
                after_ticks: r.option(Reader::u32)?,
            },
            path: Path {
                from: r.vec3()?,
                velocity: r.vec3()?,
                fall: r.f32()?,
                start: r.u32()?,
                part: r.bytes(1)?[0],
            },
            since: r.u32()?,
            rests: r.bool()?,
        };
        flying.launch.owner = r.entity()?;
        flying.launch.check().map_err(|_| WRONG)?;
        let path = &flying.path;
        // The time is limited too, so no place gets out of the reach of numbers.
        let is_right = is_in_map(path.from)
            && path.velocity.length() <= MAX_PUSH
            && (0.0..=1.0).contains(&path.fall)
            && (flying.since..=now).contains(&path.start)
            && now - flying.since <= self.longest_flight();
        is_right.then_some(flying).ok_or(WRONG)
    }

    /// The shapes themselves come from the map.
    fn read_body(&self, r: &mut Reader) -> Result<Body, Error> {
        let id = self.entity_of(r.u32()? as usize);
        let id = id.ok_or(Error::BadSave("the map lacks the shapes of an entity"))?;
        Ok(Body {
            motion: r.motion(&self.paths)?,
            jumped: r.bool()?,
            hidden: r.bool()?,
            is_there: r.bool()?,
            blocked: r.bool()?,
            loose: r.bool()?,
            carried_by: r.player()?,
            free: r.option(Reader::free)?,
            pressed: r.option(Reader::u32)?,
            ..*self.body(id)?
        })
    }
}

fn read_flight_news(r: &mut Reader) -> Result<FlightNews, Error> {
    const WRONG: Error = Error::BadSave("what flew for an entity is wrong");
    let hits = r.short_list(MAX_WAITING, WRONG, |r| {
        Ok(FlightHit {
            flight: ProjectileId(r.u32()?),
            place: r.vec3()?,
            entity: r.entity()?,
            player: r.player()?,
        })
    })?;
    let end = |r: &mut Reader| Ok((ProjectileId(r.u32()?), r.vec3()?));
    let ends = r.short_list(MAX_WAITING, WRONG, end)?;
    let ended = ends.iter().map(|(_, place)| *place);
    let mut places = hits.iter().map(|hit| hit.place).chain(ended);
    if !places.all(is_in_map) {
        return Err(WRONG);
    }
    Ok(FlightNews {
        hits: hits.into(),
        ends: ends.into(),
    })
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

struct SavedPlayer {
    /// `None` for one who doesn't come back.
    id: Option<PlayerId>,
    using: Option<EntityId>,
    held: Option<Item>,
    control: Option<Control>,
    screen: Vec<(ScreenPlace, ScreenText)>,
}

fn screen_of(
    player: Option<PlayerId>,
    texts: Vec<(ScreenPlace, ScreenText)>,
) -> BTreeMap<(Option<PlayerId>, ScreenPlace), ScreenText> {
    let texts = texts.into_iter();
    texts.map(|(place, text)| ((player, place), text)).collect()
}

/// How a player is written: these, or from 2 on the position in the list of players.
const NOBODY: u32 = 0;
const SOMEONE_WHO_LEFT: u32 = 1;

struct Writer {
    bytes: Vec<u8>,
    players: Vec<PlayerId>,
}

impl Writer {
    fn u32(&mut self, value: u32) {
        self.bytes.extend(value.to_le_bytes());
    }
    fn u64(&mut self, value: u64) {
        self.bytes.extend(value.to_le_bytes());
    }
    fn bool(&mut self, value: bool) {
        self.bytes.push(value.into());
    }
    fn count(&mut self, count: usize) {
        self.u32(count as u32);
    }
    fn position(&self, player: PlayerId) -> Option<usize> {
        self.players.iter().position(|id| *id == player)
    }
    fn player(&mut self, player: Option<PlayerId>) {
        self.u32(match player {
            None => NOBODY,
            Some(id) => (self.position(id)).map_or(SOMEONE_WHO_LEFT, |position| {
                SOMEONE_WHO_LEFT + 1 + position as u32
            }),
        });
    }
    /// Only those who have not left.
    fn present(&mut self, players: &[PlayerId]) {
        let players = players.iter().copied();
        let players: Vec<_> = players.filter(|id| self.position(*id).is_some()).collect();
        self.count(players.len());
        for player in players {
            self.player(Some(player));
        }
    }
    /// The texts for one player, or for everyone.
    fn screen(&mut self, world: &World, player: Option<PlayerId>) {
        for place in ScreenPlace::ALL {
            let text = world.screens.0.get(&(player, place));
            self.option(text, |w, text| w.text(text.as_str()));
        }
    }
    fn text(&mut self, text: &str) {
        self.count(text.len());
        self.bytes.extend(text.as_bytes());
    }
    fn f32(&mut self, value: f32) {
        self.bytes.extend(value.to_le_bytes());
    }
    fn vec3(&mut self, vector: Vec3) {
        let bytes = vector.to_array().map(f32::to_le_bytes);
        self.bytes.extend(bytes.as_flattened());
    }
    fn control(&mut self, control: &Control) {
        self.u64(control.entity.to_bits());
        self.option(control.camera, Self::vec3);
        self.option(control.limits, |w, limits| {
            for number in [limits.yaw, limits.pitch, limits.aside, limits.upward] {
                w.f32(number);
            }
        });
        self.option(control.before, |w, look| {
            look.into_iter().for_each(|number| w.f32(number));
        });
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
                self.bytes.push(0);
                self.bool(*value);
            }
            Value::Number(number) => {
                self.bytes.push(1);
                self.u64(number.to_bits());
            }
            Value::Text(text) => {
                self.bytes.push(2);
                self.text(text);
            }
            Value::Vector(vector) => {
                self.bytes.push(3);
                self.vec3(*vector);
            }
            Value::Entity(id) => {
                self.bytes.push(4);
                self.entity(*id);
            }
        }
    }
    /// Without an id that nobody had: it could belong to a later entity, and `restore`
    /// refuses it.
    fn value_in(&mut self, value: &Value, slots: &[Slot]) {
        match value {
            Value::Entity(Some(id)) if !was_given(slots, *id) => self.value(&Value::Entity(None)),
            value => self.value(value),
        }
    }
    fn message(&mut self, message: &Message, slots: &[Slot]) {
        self.text(message.name());
        self.count(message.values().len());
        for value in message.values() {
            match value {
                Detail::Value(value) => {
                    self.bool(false);
                    self.value_in(value, slots);
                }
                Detail::Player(player) => {
                    self.bool(true);
                    self.player(Some(*player));
                }
            }
        }
    }
    fn entity(&mut self, id: Option<EntityId>) {
        self.option(id, |w, id| w.u64(id.to_bits()));
    }
    fn f64(&mut self, value: f64) {
        self.bytes.extend(value.to_le_bytes());
    }
    fn pose(&mut self, pose: Pose) {
        self.vec3(pose.place());
        let turn = pose.turn().to_array().map(f32::to_le_bytes);
        self.bytes.extend(turn.as_flattened());
        self.vec3(pose.pivot());
    }
    fn motion(&mut self, motion: Motion) {
        match motion.way() {
            Way::Still(pose) => {
                self.bytes.push(0);
                self.pose(pose);
            }
            Way::Line(line) => {
                self.bytes.push(1);
                self.pose(line.from);
                self.vec3(line.to);
                self.u32(line.start);
                self.u32(line.ticks);
            }
            Way::Turn(turn) => {
                self.bytes.push(2);
                self.pose(turn.base);
                self.vec3(turn.axis);
                self.f32(turn.from);
                self.f32(turn.to);
                self.u32(turn.start);
                self.f32(turn.speed);
            }
            Way::Follow(follow) => {
                self.bytes.push(3);
                self.u32(follow.path.into());
                self.f64(follow.home);
                self.u32(follow.home_path.into());
                self.f64(follow.from);
                self.f64(follow.to);
                self.u32(follow.start);
                self.f32(follow.enter);
                self.f32(follow.speed);
                self.f32(follow.gain);
                self.f32(follow.axles);
                self.bytes.push(follow.faces as u8);
            }
            Way::Broken { pose, tick } => {
                self.bytes.push(4);
                self.pose(pose);
                self.u32(tick);
            }
            Way::Tumble(tumble) => {
                self.bytes.push(5);
                self.pose(tumble.from);
                self.vec3(tumble.to);
                (tumble.turn.to_array().into_iter()).for_each(|number| self.f32(number));
                self.u32(tumble.start);
                self.u32(tumble.ticks);
            }
        }
    }
    fn follows(&mut self, follows: Follows) {
        self.f64(follows.distance);
        self.option(follows.axles, Self::f32);
        self.option(follows.faces, |w, faces| w.bytes.push(faces as u8));
        self.option(follows.spot, |w, spot| {
            w.u32(spot.path.into());
            w.f64(spot.home);
            w.u32(spot.home_path.into());
            w.f64(spot.behind);
        });
        self.u64(follows.leader.to_bits());
    }
    fn flying(&mut self, flying: &Flying) {
        self.u32(flying.id.0);
        let launch = &flying.launch;
        self.text(launch.model.name());
        self.vec3(launch.position);
        self.vec3(launch.velocity);
        self.player(launch.by);
        self.bool(launch.falls);
        self.bool(launch.bounces);
        self.option(launch.after_ticks, Self::u32);
        let path = &flying.path;
        self.vec3(path.from);
        self.vec3(path.velocity);
        self.f32(path.fall);
        self.u32(path.start);
        self.bytes.push(path.part);
        self.u32(flying.since);
        self.bool(flying.rests);
    }
    /// Neither of them flies.
    fn carried(&mut self, owner: Owner, carrier: Carrier) {
        let (player, entity) = match owner {
            Owner::Player(id) => (Some(id), None),
            Owner::Entity(id) => (None, Some(id)),
            Owner::Flight(_) => (None, None),
        };
        self.player(player);
        self.entity(entity);
        let (player, entity, place) = match carrier {
            Carrier::Player(id) => (Some(id), None, Vec3::ZERO),
            Carrier::Entity(id) => (None, Some(id), Vec3::ZERO),
            Carrier::Place(place) => (None, None, place),
            Carrier::Flight(_) => (None, None, Vec3::ZERO),
        };
        self.player(player);
        self.entity(entity);
        self.vec3(place);
    }
    fn carried_light(&mut self, owner: Owner, shining: &Shining) {
        self.carried(owner, shining.carrier);
        self.u32(shining.since);
        let light = &shining.light;
        self.bytes.extend(light.color());
        self.f32(light.brightness());
        self.f32(light.radius());
        self.vec3(light.offset());
        self.option(light.beam(), |w, beam| {
            w.f32(beam.angle);
            w.vec3(beam.direction);
        });
    }
    fn ongoing_sound(&mut self, sound: &OngoingSound) {
        self.text(sound.name());
        self.f32(sound.range());
        self.f32(sound.volume());
        self.f32(sound.fade());
    }
    fn sound_area(&mut self, area: &SoundArea) {
        area.corners().into_iter().for_each(|at| self.vec3(at));
        self.option(area.sound(), Self::text);
        self.f32(area.volume());
        self.f32(area.echo());
        self.f32(area.fade());
    }
    fn body(&mut self, body: &Body) {
        self.count(body.mover);
        self.motion(body.motion);
        self.bool(body.jumped);
        self.bool(body.hidden);
        self.bool(body.is_there);
        self.bool(body.blocked);
        self.bool(body.loose);
        self.player(body.carried_by);
        self.option(body.free, |w, free| {
            w.vec3(free.velocity);
            w.vec3(free.spin);
            w.bool(free.floats);
            w.bool(free.rests);
        });
        self.option(body.pressed, Self::u32);
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    /// As in the save. `None` for those who don't come back.
    players: Vec<Option<PlayerId>>,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let split = self.bytes.split_at_checked(count);
        let (bytes, rest) = split.ok_or(Error::BadSave("it is cut off"))?;
        self.bytes = rest;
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
    fn player(&mut self) -> Result<Option<PlayerId>, Error> {
        Ok(match self.u32()? {
            NOBODY => None,
            SOMEONE_WHO_LEFT => Some(LEFT),
            position => {
                let player = self.players.get((position - SOMEONE_WHO_LEFT - 1) as usize);
                let player = player.ok_or(Error::BadSave("it refers to an unknown player"))?;
                Some(player.unwrap_or(LEFT))
            }
        })
    }
    /// Without those who have left.
    fn present(&mut self) -> Result<Vec<PlayerId>, Error> {
        let players = self.list(Self::player)?.into_iter().flatten();
        Ok(players.filter(|id| *id != LEFT).collect())
    }
    fn screen(&mut self) -> Result<Vec<(ScreenPlace, ScreenText)>, Error> {
        let mut texts = Vec::new();
        for place in ScreenPlace::ALL {
            let text = self.option(|r| {
                ScreenText::new(r.text()?)
                    .map_err(|_| Error::BadSave("a text on the screen is wrong"))
            })?;
            texts.extend(text.map(|text| (place, text)));
        }
        Ok(texts)
    }
    fn strength(&mut self) -> Result<f32, Error> {
        let strength = self.f32()?;
        let is_right = strength >= 0.0 && strength.is_finite();
        is_right
            .then_some(strength)
            .ok_or(Error::BadSave("the strength of a blow is wrong"))
    }
    fn f32(&mut self) -> Result<f32, Error> {
        Ok(f32::from_le_bytes(self.array()?))
    }
    fn control(&mut self) -> Result<Control, Error> {
        let wrong = || Error::BadSave("how a player controls something is wrong");
        let entity = EntityId::from_bits(self.u64()?);
        let camera = self.option(Self::vec3)?;
        let limits = self.option(|r| {
            Ok(LookLimits {
                yaw: r.f32()?,
                pitch: r.f32()?,
                aside: r.f32()?,
                upward: r.f32()?,
            })
        })?;
        let before = self.option(|r| Ok([r.f32()?, r.f32()?]))?;
        let is_right = camera.is_none_or(is_near)
            && limits.is_none_or(|limits| limits.is_possible())
            && before.is_none_or(|[yaw, pitch]| yaw.is_finite() && pitch.abs() <= FRAC_PI_2);
        let control = Control {
            entity,
            camera,
            limits,
            before,
        };
        is_right.then_some(control).ok_or_else(wrong)
    }
    fn vec3(&mut self) -> Result<Vec3, Error> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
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
    /// The same, but it refuses more than `most` before they take far more memory than
    /// the save.
    fn short_list<T>(
        &mut self,
        most: usize,
        too_many: Error,
        mut read: impl FnMut(&mut Self) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        let count = self.u32()?;
        if count as usize > most {
            return Err(too_many);
        }
        (0..count).map(|_| read(self)).collect()
    }
    fn value(&mut self) -> Result<Value, Error> {
        Ok(match self.array()? {
            [0] => Value::Bool(self.bool()?),
            [1] => Value::Number(f64::from_bits(self.u64()?)),
            [2] => self.text()?.into(),
            [3] => Value::Vector(self.vec3()?),
            [4] => Value::Entity(self.entity()?),
            _ => return Err(Error::BadSave("a value is of no known kind")),
        })
    }
    /// Who has a light or a sound, and what moves it. Which entities there are is still to
    /// be checked.
    fn carried(&mut self, wrong: Error) -> Result<(Owner, Carrier), Error> {
        let owner = match (self.player()?, self.entity()?) {
            (Some(id), None) => Owner::Player(id),
            (None, Some(id)) => Owner::Entity(id),
            _ => return Err(wrong),
        };
        let (player, entity, place) = (self.player()?, self.entity()?, self.vec3()?);
        let is_near = place.abs().cmple(Vec3::splat(Sound::MAX_PLACE)).all();
        let carrier = match (player, entity) {
            (Some(id), None) => Carrier::Player(id),
            (None, Some(id)) => Carrier::Entity(id),
            (None, None) if is_near => Carrier::Place(place),
            _ => return Err(wrong),
        };
        Ok((owner, carrier))
    }
    /// `now` is the tick of the save.
    fn carried_light(&mut self, now: u32) -> Result<(Owner, Shining), Error> {
        const WRONG: Error = Error::BadSave("a moving light is wrong");
        let (owner, carrier) = self.carried(WRONG)?;
        let since = self.u32()?;
        if since > now {
            return Err(WRONG);
        }
        let light = Light::new(self.array()?, self.f32()?, self.f32()?);
        let light = light.map_err(|_| WRONG)?;
        let mut light = light.at(self.vec3()?).map_err(|_| WRONG)?;
        if let Some((angle, direction)) = self.option(|r| Ok((r.f32()?, r.vec3()?)))? {
            light = light.spot(angle, direction).map_err(|_| WRONG)?;
        }
        let shining = Shining {
            light,
            carrier,
            since,
            fades: None,
        };
        Ok((owner, shining))
    }
    fn ongoing(&mut self) -> Result<(Owner, Carrier, OngoingSound), Error> {
        const WRONG: Error = Error::BadSave("a sound that goes on is wrong");
        let (owner, carrier) = self.carried(WRONG)?;
        let sound = OngoingSound::new(self.text()?, self.f32()?, self.f32()?, self.f32()?);
        Ok((owner, carrier, sound.map_err(|_| WRONG)?))
    }
    fn sound_area(&mut self) -> Result<SoundArea, Error> {
        let corners = [self.vec3()?, self.vec3()?];
        let sound = self.option(Self::text)?;
        let area = SoundArea::new(corners, sound, self.f32()?, self.f32()?, self.f32()?);
        area.map_err(|_| Error::BadSave("an area with a sound is wrong"))
    }
    fn message(&mut self) -> Result<Message, Error> {
        const WRONG: Error = Error::BadSave("a message is wrong");
        let name = self.text()?;
        let values = self.list(|r| {
            Ok(match r.bool()? {
                false => Detail::Value(r.value()?),
                true => Detail::Player(r.player()?.ok_or(WRONG)?),
            })
        })?;
        Message::new(name, values).map_err(|_| WRONG)
    }
    fn entity(&mut self) -> Result<Option<EntityId>, Error> {
        self.option(|r| Ok(EntityId::from_bits(r.u64()?)))
    }
    fn f64(&mut self) -> Result<f64, Error> {
        Ok(f64::from_le_bytes(self.array()?))
    }
    fn pose(&mut self) -> Result<Pose, Error> {
        let place = self.vec3()?;
        let turn = Quat::from_xyzw(self.f32()?, self.f32()?, self.f32()?, self.f32()?);
        Pose::new(place, turn, self.vec3()?).ok_or(BAD_MOTION)
    }
    fn free(&mut self) -> Result<Free, Error> {
        let free = Free {
            velocity: self.vec3()?,
            spin: self.vec3()?,
            floats: self.bool()?,
            rests: self.bool()?,
        };
        let is_right = [free.velocity, free.spin]
            .iter()
            .all(|speed| speed.is_finite() && speed.abs().max_element() <= MAX_PUSH);
        is_right.then_some(free).ok_or(BAD_MOTION)
    }
    fn faces(&mut self) -> Result<Faces, Error> {
        let faces = Faces::ALL.get(usize::from(self.bytes(1)?[0]));
        faces.copied().ok_or(BAD_MOTION)
    }
    /// Without who is in front, which `World::line_up` finds out.
    fn follows(&mut self, paths: &Paths) -> Result<Follows, Error> {
        let follows = Follows {
            distance: self.f64()?,
            axles: self.option(Self::f32)?,
            faces: self.option(Self::faces)?,
            spot: self.option(|r| {
                Ok(Spot {
                    path: r.path(paths)?,
                    home: r.f64()?,
                    home_path: r.path(paths)?,
                    behind: r.f64()?,
                })
            })?,
            ..Follows::new(EntityId::from_bits(self.u64()?))
        };
        let spot = follows.spot;
        let behind = Behind {
            distance: spot.map_or(0.0, |spot| spot.behind),
            home: spot.map_or(0.0, |spot| spot.home),
            home_path: spot.map_or(0, |spot| spot.home_path),
            axles: follows.axles.unwrap_or(0.0),
            faces: Faces::default(),
        };
        let is_right = behind.is_possible() && follows.distance.is_finite();
        is_right.then_some(follows).ok_or(BAD_MOTION)
    }
    fn path(&mut self, paths: &Paths) -> Result<u16, Error> {
        let path = u16::try_from(self.u32()?).ok();
        let path = path.filter(|path| paths.get(*path).is_some());
        path.ok_or(Error::BadSave(
            "the map lacks a path that something follows",
        ))
    }
    /// `paths` are those of the map.
    fn motion(&mut self, paths: &Paths) -> Result<Motion, Error> {
        let way = match self.array()? {
            [0] => Way::Still(self.pose()?),
            [1] => Way::Line(Line {
                from: self.pose()?,
                to: self.vec3()?,
                start: self.u32()?,
                ticks: self.u32()?,
            }),
            [2] => Way::Turn(Turn {
                base: self.pose()?,
                axis: self.vec3()?,
                from: self.f32()?,
                to: self.f32()?,
                start: self.u32()?,
                speed: self.f32()?,
            }),
            [3] => Way::Follow(Follow {
                path: self.path(paths)?,
                home: self.f64()?,
                home_path: self.path(paths)?,
                from: self.f64()?,
                to: self.f64()?,
                start: self.u32()?,
                enter: self.f32()?,
                speed: self.f32()?,
                gain: self.f32()?,
                axles: self.f32()?,
                faces: self.faces()?,
            }),
            [4] => Way::Broken {
                pose: self.pose()?,
                tick: self.u32()?,
            },
            [5] => Way::Tumble(Tumble {
                from: self.pose()?,
                to: self.vec3()?,
                turn: Quat::from_xyzw(self.f32()?, self.f32()?, self.f32()?, self.f32()?),
                start: self.u32()?,
                ticks: self.u32()?,
            }),
            _ => return Err(BAD_MOTION),
        };
        Motion::checked(way).ok_or(BAD_MOTION)
    }
}
