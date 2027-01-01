// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, World};
use glam::{Quat, Vec3};
use map_api::MAX_COORDINATE;
use physics_api::{BadStart, PlayerState};
use std::f32::consts::TAU;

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
    /// The same seen from above, in radians, which also counts for those who look straight
    /// up or down.
    pub yaw: f32,
    /// Where they want to walk, from their keys: level, and 1 long at full speed.
    pub wish: Vec3,
    pub actions: Actions,
    /// Speed that logic gives them. The program that runs the world adds it to
    /// their own after each step.
    pub push: Vec3,
    /// Logic put them where they are now. The program that runs the world then takes over
    /// their `state` and `yaw`, before it adds the `push`.
    pub was_put: bool,
    /// Logic turned their look. The program then takes over their `yaw` and
    /// [`pitch`](Self::pitch).
    pub was_turned: bool,
}

/// Where [`World::put_player`] puts someone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    pub feet: Vec3,
    /// Where they look then, seen from above, in radians. `None` leaves it as it is.
    pub yaw: Option<f32>,
    /// They go on as fast as before, and turn with their look. Otherwise they stand still.
    pub keeps_speed: bool,
}

/// What a player does of the game's own actions, one bit for each, in the order of
/// [`World::set_actions`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    /// Also those that were only held for a moment since the last step.
    pub held: u16,
    /// Began since the last step.
    pub pressed: u16,
}

impl Player {
    pub fn new(id: PlayerId, state: PlayerState, direction: Vec3) -> Self {
        Self {
            id,
            state,
            direction,
            yaw: direction.y.atan2(direction.x),
            wish: Vec3::ZERO,
            actions: Actions::default(),
            push: Vec3::ZERO,
            was_put: false,
            was_turned: false,
        }
    }
}

impl World {
    /// The names of the actions that only the game knows. Those after the first 16 have
    /// no bit, so they are left out. The program that runs the world calls this once.
    pub fn set_actions(&mut self, names: Vec<String>) {
        self.actions = names;
        self.actions.truncate(u16::BITS as usize);
    }

    pub fn actions(&self) -> &[String] {
        &self.actions
    }

    /// The number of the game's own action with this name.
    pub fn action(&self, name: &str) -> Result<usize, Error> {
        let found = self.actions.iter().position(|action| action == name);
        found.ok_or_else(|| Error::UnknownAction {
            name: name.into(),
            known: self.actions.clone(),
        })
    }

    /// `None` once they have left.
    pub fn player(&self, id: PlayerId) -> Option<&Player> {
        self.players().iter().find(|player| player.id == id)
    }

    /// Puts a player somewhere at once, standing. Returns whether there was room: no shape
    /// and no other player. Without room, nothing happens. Whatever runs later in this step
    /// already finds them there. Whoever has [fallen](Self::fall) stands up.
    pub fn put_player(&mut self, id: PlayerId, arrival: Arrival) -> bool {
        let Arrival {
            feet,
            yaw,
            keeps_speed,
        } = arrival;
        let is_in_map = feet.abs().cmple(Vec3::splat(MAX_COORDINATE)).all();
        if !is_in_map || yaw.is_some_and(|yaw| !yaw.is_finite()) || !self.has_room(id, feet) {
            return false;
        }
        let Some(player) = self.players.iter_mut().find(|player| player.id == id) else {
            return false;
        };
        // While they see from elsewhere, that view stays, and their own look turns.
        let control = self.controls.get_mut(&id);
        let before = control.and_then(|control| control.before.as_mut());
        let sees_elsewhere = before.is_some();
        let look = before.map_or(&mut player.yaw, |[yaw, _]| yaw);
        let turn = yaw.map_or(0.0, |yaw| yaw % TAU - *look);
        *look += turn;
        let turned = Quat::from_rotation_z(turn);
        let share = if keeps_speed { 1.0 } else { 0.0 };
        player.state = PlayerState {
            velocity: turned * player.state.velocity * share,
            // Or a held key would count as a new press.
            jump_held: player.state.jump_held,
            ..PlayerState::at(feet)
        };
        player.push = turned * player.push * share;
        if !sees_elsewhere {
            player.direction = turned * player.direction;
            player.wish = turned * player.wish;
        }
        player.was_put = true;
        self.falling.stand(id);
        if let Some(ridden) = &self.ridden {
            ridden.borrow_mut().remove(&id);
        }
        true
    }

    /// Whether a player can stand there without being in anyone or anything else.
    fn has_room(&self, id: PlayerId, feet: Vec3) -> bool {
        self.is_free_of_others(id, feet)
            && self
                .physics()
                .is_none_or(|physics| physics.check_start(feet) != Err(BadStart::Blocked))
    }

    /// The same, and there is a floor somewhere below.
    pub(crate) fn can_stand(&self, id: PlayerId, feet: Vec3) -> bool {
        self.is_free_of_others(id, feet)
            && self
                .physics()
                .is_none_or(|physics| physics.check_start(feet).is_ok())
    }

    /// Whoever has fallen is in nobody's way.
    fn is_free_of_others(&self, id: PlayerId, feet: Vec3) -> bool {
        let body = PlayerState::at(feet).bounds();
        let others = self.players.iter().filter(|player| player.id != id);
        let mut others = others.filter(|player| !self.falling.is_fallen(player.id));
        !others.any(|other| other.state.bounds().overlaps(&body))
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
