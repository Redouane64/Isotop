// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, PlayerId, World};

/// The use key. The program that runs the world decides what a player reaches.
/// A quick press and its release are both kept until the logic of the entity runs.
/// If it finds both, the press came first, and nobody holds the entity now.
impl World {
    /// A player begins to use an entity. Each press needs one
    /// [`release`](Self::release).
    pub fn press(&mut self, id: EntityId, player: PlayerId) -> Result<(), Error> {
        let entity = self.entity_mut(id)?;
        entity.user = Some(player);
        entity.pressed = true;
        entity.released = false;
        entity.holders += 1;
        Ok(())
    }

    /// A player who pressed it lets go, turned away or left.
    pub fn release(&mut self, id: EntityId) -> Result<(), Error> {
        let entity = self.entity_mut(id)?;
        entity.holders = entity.holders.saturating_sub(1);
        entity.released |= entity.holders == 0;
        Ok(())
    }

    /// Whether a player has pressed this entity since the last call.
    pub fn take_press(&mut self, id: EntityId) -> Result<bool, Error> {
        Ok(std::mem::take(&mut self.entity_mut(id)?.pressed))
    }

    /// Whether the last player who held this entity has let go of it since the
    /// last call.
    pub fn take_release(&mut self, id: EntityId) -> Result<bool, Error> {
        Ok(std::mem::take(&mut self.entity_mut(id)?.released))
    }

    /// Whether something was in the way of its shapes since the last call. Unlike
    /// [`Body::blocked`](crate::Body::blocked), this waits for logic that does not
    /// run at every step.
    pub fn take_blocked(&mut self, id: EntityId) -> Result<bool, Error> {
        Ok(std::mem::take(&mut self.entity_mut(id)?.blocked))
    }
}
