// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, World};
use glam::Vec3;
use physics_api::PlayerState;

/// Refers to someone who plays, from when they join until they leave, and never to
/// anyone else. It says nothing about who they are or where they play from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerId(u64);

impl PlayerId {
    /// The program that runs the world gives everyone who joins the next number.
    /// It never gets near the highest ones.
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// The whole id, for a scripting language that keeps it as one number.
    pub const fn to_bits(self) -> u64 {
        self.0
    }
}

/// What logic can know about someone who plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player {
    pub id: PlayerId,
    pub state: PlayerState,
    /// Where they look, with a length of 1.
    pub direction: Vec3,
    /// Where they want to walk, from their keys: level, and 1 long at full speed.
    pub wish: Vec3,
    /// Holds the key that throws and shoots.
    pub fire: bool,
    /// Speed that logic gives them. The program that runs the world adds it to
    /// their own after each step.
    pub push: Vec3,
}

impl Player {
    pub fn new(id: PlayerId, state: PlayerState, direction: Vec3) -> Self {
        Self {
            id,
            state,
            direction,
            wish: Vec3::ZERO,
            fire: false,
            push: Vec3::ZERO,
        }
    }
}

impl World {
    /// `None` once they have left.
    pub fn player(&self, id: PlayerId) -> Option<&Player> {
        self.players().iter().find(|player| player.id == id)
    }

    /// Whoever used, touched or activated an entity last, if it was a player who
    /// is still there. What an entity activates through its links gets the same
    /// one.
    pub fn user(&self, id: EntityId) -> Result<Option<PlayerId>, Error> {
        let user = self.entity(id)?.user;
        Ok(user.filter(|user| self.player(*user).is_some()))
    }

    pub fn set_user(&mut self, id: EntityId, user: Option<PlayerId>) -> Result<(), Error> {
        self.entity_mut(id)?.user = user;
        Ok(())
    }
}

impl World {
    /// Lets a player do something that others see, on top of how they move, or ends
    /// that. The name is one of the actions beside their model. Only the last call
    /// for a player in one step counts.
    pub fn animate(&mut self, player: PlayerId, action: Option<&str>) {
        self.doings.retain(|(other, _)| *other != player);
        self.doings.push((player, action.map(Into::into)));
    }

    /// What players began to do since the last step began.
    pub fn doings(&self) -> &[(PlayerId, Option<String>)] {
        &self.doings
    }
}
