// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players who go on where they were: in a saved game, or on another map.
//!
//! `save_format` says what is in a saved game, and the world fills in most of it. Here the
//! player gets their place and their item, and the map what tells it apart.

use crate::falling::Falling;
use crate::{ItemLuggage, Player, Server, Start};
use glam::Vec3;
use item_scripts::{MAX_VALUES, Turn};
use physics_api::{Bounds, PlayerState};
use recordings::Event;
use save_format as file;
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::FRAC_PI_2;
use std::fmt;
use world::{EntityId, Item, MAX_PUSH, PlayerId, Value};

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
    /// This is not what a server saved.
    Damaged(&'static str),
    /// Nor are these bytes.
    Unreadable(file::Error),
    /// Whoever made the map gave it another [number](map_api::Map::saves) since, so a game
    /// that was saved before can't go on there.
    StartsAnew,
    World(world::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SeveralPlayers => f.write_str("this only works for someone who plays alone"),
            Self::NotNew => f.write_str("this only works before a game has begun"),
            Self::Damaged(why) => write!(f, "can't restore a saved game: {why}"),
            Self::Unreadable(why) => write!(f, "can't restore a saved game: {why}"),
            Self::StartsAnew => f.write_str("its map has changed too much since"),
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

    /// The world knows the rest.
    fn write(&self, server: &Server, saved: &mut file::Player) {
        let state = &self.state;
        *saved = file::Player {
            position: state.position.to_array(),
            velocity: state.velocity.to_array(),
            yaw: self.yaw,
            pitch: self.pitch,
            walk: self.walk,
            on_ground: state.on_ground,
            ducked: state.ducked,
            jump_held: state.jump_held,
            off_ladder: state.off_ladder,
            use_held: self.use_held,
            item: self.item.as_ref().map(|item| item.write(server)),
            uses: saved.uses,
            holds: saved.holds.take(),
            controls: saved.controls.take(),
            texts: std::mem::take(&mut saved.texts),
        };
    }

    fn read(saved: &file::Player, server: &Server, id: PlayerId) -> Result<Self, SaveError> {
        let new = Self {
            id,
            state: PlayerState {
                position: saved.position.into(),
                velocity: saved.velocity.into(),
                on_ground: saved.on_ground,
                ducked: saved.ducked,
                jump_held: saved.jump_held,
                off_ladder: saved.off_ladder,
            },
            yaw: saved.yaw,
            pitch: saved.pitch,
            walk: saved.walk,
            use_held: saved.use_held,
            using: None,
            item: None,
        };
        let state = &new.state;
        // False for what is not a number.
        let is_right = state.position.abs().cmple(Vec3::splat(FURTHEST)).all()
            && state.velocity.abs().cmple(Vec3::splat(MAX_PUSH)).all()
            && new.yaw.is_finite()
            && new.pitch.abs() <= FRAC_PI_2
            && !new.walk.contains(&i8::MIN);
        if !is_right {
            return Err(SaveError::Damaged("a player is where nobody can be"));
        }
        let item = saved.item.as_ref();
        let item = item
            .map(|item| ItemLuggage::read(item, server))
            .transpose()?;
        Ok(Self { item, ..new })
    }
}

impl ItemLuggage {
    fn write(&self, server: &Server) -> file::Item {
        let names = |held: u16| {
            let names = server.world.actions().iter().enumerate();
            let names =
                names.filter(|(bit, _)| held.checked_shr(*bit as u32).unwrap_or(0) & 1 == 1);
            names.map(|(_, name)| name.clone()).collect()
        };
        file::Item {
            name: self.item.clone(),
            values: self.values.iter().cloned().collect(),
            tilt_up: self.tilt.up,
            tilt_left: self.tilt.left,
            age: self.age,
            late: self.late,
            held: names(self.held),
            blocked: names(self.blocked),
        }
    }

    /// Without the keys of actions that the game no longer has.
    fn read(saved: &file::Item, server: &Server) -> Result<Self, SaveError> {
        if saved.values.len() > MAX_VALUES {
            return Err(SaveError::Damaged("an item has too many numbers"));
        }
        let mut names = saved.values.keys();
        if !world::is_name(&saved.name, Item::MAX_NAME)
            || !names.all(|name| world::is_name(name, item_scripts::MAX_NAME))
        {
            return Err(SaveError::Damaged("something has no real name"));
        }
        if !saved.values.values().all(|value| value.is_finite()) {
            return Err(SaveError::Damaged("a number of an item is none"));
        }
        let tilt = Turn {
            up: saved.tilt_up,
            left: saved.tilt_left,
        };
        if !tilt.is_possible() {
            return Err(SaveError::Damaged("an item is turned too far"));
        }
        let actions = server.world.actions().iter().enumerate();
        let bits = |names: &[String]| {
            let held = actions.clone().filter(|(_, name)| names.contains(name));
            held.fold(0, |bits, (bit, _)| {
                bits | 1u16.checked_shl(bit as u32).unwrap_or(0)
            })
        };
        Ok(Self {
            item: saved.name.clone(),
            values: saved.values.clone().into_iter().collect(),
            tilt,
            age: saved.age,
            late: saved.late,
            held: bits(&saved.held),
            blocked: bits(&saved.blocked),
        })
    }
}

impl Server {
    /// The whole game, for [`restore`](Self::restore): the world, and the player if
    /// one plays. It says nothing about their computer, and leaves out what logic keeps
    /// with [`World::keep`](world::World::keep).
    pub fn save(&self) -> Result<file::State, SaveError> {
        let player = self.lone_player()?;
        let players: Vec<_> = player.iter().map(|p| (p.id, p.using)).collect();
        let mut state = self.world.save_with(&players);
        state.map.checksum = self.map_checksum;
        state.map.saves = self.map_saves;
        for (player, saved) in player.iter().zip(&mut state.players) {
            player.write(self, saved);
        }
        state.bodies = file::Apart(self.falling.write());
        Ok(state)
    }

    /// Goes on from what [`save`](Self::save) returned. This server must be new, and of the
    /// same map or a later version of it: see [`World::restore`](world::World::restore). The
    /// world then waits for the first who joins, and who takes over everything from the saved
    /// player. If that one would now be inside a shape, they appear at a spawn. The numbers of
    /// an item that its script doesn't have when the player joins are left out. Set the
    /// actions before. If this fails, nothing changes.
    ///
    /// Returns whether something about the map or its entities is not as it was. The state
    /// can come from a stranger.
    pub fn restore(&mut self, saved: &file::State) -> Result<bool, SaveError> {
        self.check_new()?;
        if saved.map.saves != self.map_saves {
            return Err(SaveError::StartsAnew);
        }
        let id = PlayerId::from_bits(self.joined + 1);
        let player = match &saved.players[..] {
            [] => None,
            [player] => Some(Newcomer::read(player, self, id)?),
            _ => return Err(SaveError::SeveralPlayers),
        };
        let ragdolls = Falling::read(&saved.bodies.0, player.is_some());
        let before: Vec<EntityId> = self.world.ids_from_map().map(|(_, id)| id).collect();
        let ids: Vec<PlayerId> = player.iter().map(|player| player.id).collect();
        let is_same = saved.map.checksum == self.map_checksum;
        let restored = self.world.restore_with(saved, &ids, is_same);
        let restored = restored.map_err(SaveError::World)?;
        self.tick = self.world.tick();
        self.movers.restore(&self.world);
        let now = self.world.ids_from_map().map(|(_, id)| id);
        let now: HashMap<EntityId, EntityId> = before.into_iter().zip(now).collect();
        for switches in [&mut self.lamps, &mut self.flows] {
            for id in switches.0.iter_mut().flatten() {
                *id = now.get(id).copied().unwrap_or(*id);
            }
        }
        self.flows
            .apply(&self.world, self.physics.borrow_mut().as_mut());
        self.record_restored(saved);
        let has_changed = !is_same || restored.has_changed;
        let has_fallen = self.restore_ragdolls(ragdolls, ids.first().copied());
        let Some(mut player) = player else {
            return Ok(has_changed);
        };
        player.using = restored.using.into_iter().flatten().next();
        let control = saved.players[0].controls.as_ref();
        if let Some([yaw, pitch]) = control.and_then(|control| control.before)
            && self.world.controlled(player.id).is_none()
        {
            // What they controlled is gone.
            (player.yaw, player.pitch) = (yaw, pitch);
        }
        if !has_fallen && self.is_stuck(&player.state) {
            tracing::warn!("the saved player would be inside a shape, so they start anew");
            let start = self.choose_spawn();
            player.state = PlayerState::at(start.position);
            (player.yaw, player.pitch) = (start.yaw, start.pitch);
        }
        self.expect(player);
        Ok(has_changed)
    }

    fn record_restored(&mut self, saved: &file::State) {
        self.recorder.add(|| {
            // One that is too large could not be saved either. A replay then says so.
            Event::Restored(file::encode(saved).unwrap_or_default())
        });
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
            self.record_restored(&saved);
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
