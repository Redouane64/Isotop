// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players who go on where they were: in a saved game, or on another map.
//!
//! A saved server is a version, a list of players, the entities that can change lights
//! and forces, the bodies that fall or lie, and the world. Every number is little-endian.
//! The present game has one player at most in it.

use crate::falling::Falling;
use crate::lamps::Switches;
use crate::{ItemLuggage, Player, Server, Start};
use glam::Vec3;
use item_scripts::{MAX_VALUES, Turn};
use map_api::{MAX_FLOWS, MAX_SWITCHED};
use physics_api::{Bounds, PlayerState};
use recordings::Event;
use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_2;
use std::fmt;
use world::{EntityId, Item, MAX_PUSH, PlayerId, Value};

const VERSION: u32 = 6;
/// How far a player can be from the middle of the map, also while they fall out of it.
const FURTHEST: f32 = 3.0 * map_api::MAX_COORDINATE;
/// A player this far inside a shape, in metres, is not stuck, only badly rounded.
const TOLERANCE: f32 = 0.02;

/// Why a game can't be saved, restored or moved to another map.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveError {
    /// For now, only someone who plays alone can do this.
    SeveralPlayers,
    /// The server has already run, or expects a player.
    NotNew,
    /// The bytes are not what a server saved.
    Damaged(&'static str),
    World(world::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SeveralPlayers => f.write_str("this only works for someone who plays alone"),
            Self::NotNew => f.write_str("this only works before a game has begun"),
            Self::Damaged(why) => write!(f, "can't restore a saved game: {why}"),
            Self::World(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SaveError {}

/// What goes along to another map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Traveler {
    /// What the game keeps.
    pub kept: BTreeMap<String, Value>,
    /// `None` if nobody plays.
    pub player: Option<Traveling>,
}

/// The player who changes maps.
#[derive(Clone, Debug, PartialEq)]
pub struct Traveling {
    pub held: Option<Item>,
    /// The numbers of the script of what they hold.
    pub item: Option<ItemLuggage>,
    /// How they look and move, which only counts at a chosen place. At a spawn they
    /// stand still and look the way that the map says.
    pub yaw: f32,
    pub pitch: f32,
    pub velocity: Vec3,
}

/// A player as they join: new, or just as they were.
#[derive(Clone)]
pub(crate) struct Newcomer {
    pub id: PlayerId,
    pub state: PlayerState,
    pub yaw: f32,
    pub pitch: f32,
    pub walk: [i8; 2],
    pub use_held: bool,
    pub using: Option<EntityId>,
    pub item: Option<ItemLuggage>,
}

impl Newcomer {
    pub fn new(id: PlayerId, start: Start) -> Self {
        Self {
            id,
            state: PlayerState::at(start.position),
            yaw: start.yaw,
            pitch: start.pitch,
            walk: [0; 2],
            use_held: false,
            using: None,
            item: None,
        }
    }

    fn of(server: &Server, player: &Player) -> Self {
        Self {
            id: player.id,
            state: player.state,
            yaw: player.yaw,
            pitch: player.pitch,
            walk: player.walk,
            use_held: player.use_held,
            using: player.using,
            item: ItemLuggage::pack(server, player),
        }
    }

    /// The world saves what they use.
    fn write(&self, bytes: &mut Vec<u8>) {
        let state = &self.state;
        let numbers = [state.position, state.velocity].map(|vector| vector.to_array());
        for number in numbers.concat().iter().chain(&[self.yaw, self.pitch]) {
            bytes.extend(number.to_le_bytes());
        }
        bytes.extend(self.walk.map(|speed| speed as u8));
        let flags = [
            state.on_ground,
            state.ducked,
            state.jump_held,
            state.off_ladder,
            self.use_held,
        ];
        bytes.extend(flags.map(u8::from));
        bytes.push(self.item.is_some().into());
        if let Some(item) = &self.item {
            item.write(bytes);
        }
    }

    fn read(r: &mut &[u8], id: PlayerId) -> Result<Self, SaveError> {
        let mut numbers = [0.0; 8];
        for number in &mut numbers {
            *number = f32::from_le_bytes(take(r)?);
        }
        let walk = take::<2>(r)?.map(|speed| speed as i8);
        let mut flags = [false; 5];
        for flag in &mut flags {
            *flag = take_bool(r)?;
        }
        let [x, y, z, east, north, up, yaw, pitch] = numbers;
        let (position, velocity) = (Vec3::new(x, y, z), Vec3::new(east, north, up));
        // False for what is not a number.
        let is_right = position.abs().cmple(Vec3::splat(FURTHEST)).all()
            && velocity.abs().cmple(Vec3::splat(MAX_PUSH)).all()
            && yaw.is_finite()
            && pitch.abs() <= FRAC_PI_2
            && !walk.contains(&i8::MIN);
        if !is_right {
            return Err(SaveError::Damaged("a player is where nobody can be"));
        }
        let [on_ground, ducked, jump_held, off_ladder, use_held] = flags;
        let item = match take_bool(r)? {
            true => Some(ItemLuggage::read(r)?),
            false => None,
        };
        Ok(Self {
            id,
            state: PlayerState {
                position,
                velocity,
                on_ground,
                ducked,
                jump_held,
                off_ladder,
            },
            yaw,
            pitch,
            walk,
            use_held,
            using: None,
            item,
        })
    }
}

impl ItemLuggage {
    fn write(&self, bytes: &mut Vec<u8>) {
        write_name(&self.item, bytes);
        bytes.push(self.values.len() as u8);
        for (name, value) in &self.values {
            write_name(name, bytes);
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(self.tilt.up.to_le_bytes());
        bytes.extend(self.tilt.left.to_le_bytes());
        bytes.extend(self.age.to_le_bytes());
        bytes.push(self.late);
        bytes.extend(self.held.to_le_bytes());
        bytes.extend(self.blocked.to_le_bytes());
    }

    fn read(r: &mut &[u8]) -> Result<Self, SaveError> {
        let item = take_name(r, Item::MAX_NAME)?;
        let [count] = take(r)?;
        if usize::from(count) > MAX_VALUES {
            return Err(SaveError::Damaged("an item has too many numbers"));
        }
        let mut values = Vec::new();
        for _ in 0..count {
            let name = take_name(r, item_scripts::MAX_NAME)?;
            let value = f32::from_le_bytes(take(r)?);
            if !value.is_finite() {
                return Err(SaveError::Damaged("a number of an item is none"));
            }
            values.push((name, value));
        }
        let tilt = Turn {
            up: f32::from_le_bytes(take(r)?),
            left: f32::from_le_bytes(take(r)?),
        };
        if !tilt.is_possible() {
            return Err(SaveError::Damaged("an item is turned too far"));
        }
        Ok(Self {
            item,
            values,
            tilt,
            age: u32::from_le_bytes(take(r)?),
            late: take::<1>(r)?[0],
            held: u16::from_le_bytes(take(r)?),
            blocked: u16::from_le_bytes(take(r)?),
        })
    }
}

/// Entities keep their ids in a saved world.
impl Switches {
    fn write(&self, bytes: &mut Vec<u8>) {
        bytes.push(self.0.len() as u8);
        for id in &self.0 {
            bytes.push(id.is_some().into());
            if let Some(id) = id {
                bytes.extend(id.to_bits().to_le_bytes());
            }
        }
    }

    fn read(r: &mut &[u8], most: usize) -> Result<Self, SaveError> {
        let [count] = take(r)?;
        if usize::from(count) > most {
            return Err(SaveError::Damaged("it has too many switches"));
        }
        let id = |_| {
            Ok(match take_bool(r)? {
                true => Some(EntityId::from_bits(u64::from_le_bytes(take(r)?))),
                false => None,
            })
        };
        (0..count).map(id).collect::<Result<_, _>>().map(Self)
    }
}

/// The length of every name is limited.
fn write_name(name: &str, bytes: &mut Vec<u8>) {
    bytes.push(name.len() as u8);
    bytes.extend(name.as_bytes());
}

fn take_name(r: &mut &[u8], max: usize) -> Result<String, SaveError> {
    let [length] = take(r)?;
    let name = r.split_at_checked(length.into());
    let (name, rest) = name.ok_or(SaveError::Damaged("it is cut off"))?;
    *r = rest;
    let name = str::from_utf8(name).ok();
    let name = name.filter(|name| world::is_name(name, max));
    Ok(name
        .ok_or(SaveError::Damaged("something has no real name"))?
        .into())
}

pub(crate) fn take_bool(bytes: &mut &[u8]) -> Result<bool, SaveError> {
    match take(bytes)? {
        [0] => Ok(false),
        [1] => Ok(true),
        _ => Err(SaveError::Damaged("a yes or no is neither")),
    }
}

pub(crate) fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], SaveError> {
    let split = bytes.split_first_chunk();
    let (first, rest) = split.ok_or(SaveError::Damaged("it is cut off"))?;
    *bytes = rest;
    Ok(*first)
}

impl Server {
    /// The whole game, for [`restore`](Self::restore): the world, and the player if
    /// one plays. It says nothing about their computer, and leaves out what logic keeps
    /// with [`World::keep`](world::World::keep).
    pub fn save(&self) -> Result<Vec<u8>, SaveError> {
        let player = self.lone_player()?;
        let mut bytes = Vec::new();
        bytes.extend(VERSION.to_le_bytes());
        bytes.extend(u32::from(player.is_some()).to_le_bytes());
        if let Some(player) = &player {
            player.write(&mut bytes);
        }
        self.lamps.write(&mut bytes);
        self.flows.write(&mut bytes);
        self.falling.write(&mut bytes);
        let players: Vec<_> = player.iter().map(|p| (p.id, p.using)).collect();
        bytes.extend(self.world.save_with(&players));
        Ok(bytes)
    }

    /// Goes on from what [`save`](Self::save) returned. This server must be new, and of
    /// the same map or almost. The world then waits for the first who joins, and who
    /// takes over everything from the saved player. If that one would now be inside a
    /// shape, they appear at a spawn. The numbers of an item that its script doesn't have
    /// when the player joins are left out. If this fails, nothing changes.
    ///
    /// The bytes can come from a stranger.
    pub fn restore(&mut self, saved: &[u8]) -> Result<(), SaveError> {
        self.check_new()?;
        let mut r = saved;
        if u32::from_le_bytes(take(&mut r)?) != VERSION {
            return Err(SaveError::Damaged("it is from another version"));
        }
        let id = PlayerId::from_bits(self.joined + 1);
        let player = match u32::from_le_bytes(take(&mut r)?) {
            0 => None,
            1 => Some(Newcomer::read(&mut r, id)?),
            _ => return Err(SaveError::SeveralPlayers),
        };
        let lamps = Switches::read(&mut r, MAX_SWITCHED)?;
        let flows = Switches::read(&mut r, MAX_FLOWS)?;
        let ragdolls = Falling::read(&mut r, player.is_some())?;
        let ids: Vec<PlayerId> = player.iter().map(|player| player.id).collect();
        let using = self.world.restore_with(r, &ids).map_err(SaveError::World)?;
        self.tick = self.world.tick();
        self.movers.restore(&self.world);
        // What the save lacks stays as the map says.
        for (switches, saved) in [(&mut self.lamps, lamps), (&mut self.flows, flows)] {
            switches.0.fill(None);
            for (switch, saved) in switches.0.iter_mut().zip(saved.0) {
                *switch = saved;
            }
        }
        self.flows
            .apply(&self.world, self.physics.borrow_mut().as_mut());
        self.recorder.add(|| Event::Restored(saved.into()));
        let has_fallen = self.restore_ragdolls(ragdolls, ids.first().copied());
        let Some(mut player) = player else {
            return Ok(());
        };
        player.using = using.into_iter().flatten().next();
        if !has_fallen && self.is_stuck(&player.state) {
            tracing::warn!("the saved player would be inside a shape, so they start anew");
            let start = self.choose_spawn();
            player.state = PlayerState::at(start.position);
            (player.yaw, player.pitch) = (start.yaw, start.pitch);
        }
        self.expect(player);
        Ok(())
    }

    /// What goes along when the game moves to another map.
    pub fn traveler(&self) -> Result<Traveler, SaveError> {
        let player = self.lone_player()?.map(|player| {
            // What they control stays here, and so does a view from it.
            let control = self.world.controlled(player.id);
            let before = control.and_then(|control| control.before);
            let [yaw, pitch] = before.unwrap_or([player.yaw, player.pitch]);
            Traveling {
                held: self.world.held(player.id).cloned(),
                item: player.item,
                yaw,
                pitch,
                velocity: player.state.velocity,
            }
        });
        Ok(Traveler {
            kept: self.world.kept().clone(),
            player,
        })
    }

    /// Gives this server, which must be new, what came from another map. The world waits
    /// for the player, who appears at the entity with the name `place`: where its
    /// property `place` says, or else on top of its shapes. Without such an entity, or
    /// without room there, they appear at a spawn.
    pub fn receive_traveler(
        &mut self,
        traveler: Traveler,
        place: Option<&str>,
    ) -> Result<(), SaveError> {
        self.check_new()?;
        for (name, value) in traveler.kept {
            self.keep(&name, value).map_err(SaveError::World)?;
        }
        let Some(player) = traveler.player else {
            return Ok(());
        };
        let position = place.and_then(|name| {
            let position = self.place_of(name);
            if position.is_none() {
                tracing::warn!(name, "a player can't appear here, so they start at a spawn");
            }
            position
        });
        let start = match position {
            Some(position) => Start {
                position,
                yaw: player.yaw,
                pitch: player.pitch,
            },
            None => self.choose_spawn(),
        };
        let id = PlayerId::from_bits(self.joined + 1);
        let mut newcomer = Newcomer::new(id, start);
        if position.is_some() {
            newcomer.state.velocity = player.velocity;
        }
        self.world.hold(id, player.held);
        newcomer.item = player.item;
        self.expect(newcomer);
        // Only a player alone can arrive.
        if let Ok(saved) = self.save() {
            self.recorder.add(|| Event::Restored(saved));
            let next = self.next_spawn as u16;
            self.recorder.add(|| Event::NextSpawn(next));
        }
        Ok(())
    }

    /// Keeps a value for the logic, such as one from a saved game. See
    /// [`World::keep`](world::World::keep).
    pub fn keep(&mut self, name: &str, value: Value) -> Result<(), world::Error> {
        self.world.keep(name, Some(value.clone()))?;
        self.recorder.add(|| Event::Keep {
            name: name.into(),
            value,
        });
        Ok(())
    }

    fn check_new(&self) -> Result<(), SaveError> {
        match self.tick == 0 && self.joined == 0 {
            true => Ok(()),
            false => Err(SaveError::NotNew),
        }
    }

    fn lone_player(&self) -> Result<Option<Newcomer>, SaveError> {
        let players = self.players.iter().flatten();
        let mut players = players.map(|player| Newcomer::of(self, player));
        let player = players.next().or(self.expected.clone());
        match players.next() {
            Some(_) => Err(SaveError::SeveralPlayers),
            None => Ok(player),
        }
    }

    fn expect(&mut self, player: Newcomer) {
        self.joined += 1;
        self.expected = Some(player);
    }

    fn is_stuck(&self, state: &PlayerState) -> bool {
        let body = state.bounds();
        let (middle, half) = ((body.min + body.max) / 2.0, (body.max - body.min) / 2.0);
        let physics = self.physics.borrow();
        let contact = physics.sweep(middle, Vec3::ZERO, half - TOLERANCE);
        contact.is_some_and(|contact| contact.normal == Vec3::ZERO)
    }

    fn place_of(&self, name: &str) -> Option<Vec3> {
        let id = self.world.find(name).next()?;
        let position = self.world.get(id, "place").ok().or_else(|| {
            let Bounds { min, max } = self.world.bounds(id).ok()?;
            Some(((min + max) / 2.0).with_z(max.z + 0.01))
        })?;
        let is_in_map = position.abs().max_element() <= map_api::MAX_COORDINATE;
        let physics = self.physics.borrow();
        (is_in_map && physics.check_start(position).is_ok()).then_some(position)
    }
}
