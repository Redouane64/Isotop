// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, PlayerId, World};
use glam::Vec3;

/// Who carries what. The logic of a type decides what can be carried, and sets
/// [`Body::carried_by`](crate::Body::carried_by).
impl World {
    /// The player who carries this entity and is still in the game.
    pub fn carrier(&self, id: EntityId) -> Result<Option<PlayerId>, Error> {
        self.entity(id)?;
        let by = self.body(id).ok().and_then(|body| body.carried_by);
        Ok(by.filter(|by| self.player(*by).is_some()))
    }

    /// What a player carries: the oldest, if the game lets them carry several.
    pub fn carried(&self, player: PlayerId) -> Option<EntityId> {
        let carries = |id: &EntityId| {
            let body = self.body(*id);
            body.is_ok_and(|body| body.carried_by == Some(player))
        };
        self.ids().find(carries)
    }

    /// Takes an entity out of the hands of whoever carries it. It stays where it was held,
    /// without any speed, and appears once nobody is in the way. Whether it falls from
    /// there is up to its logic. True if someone carried it.
    pub fn put_down(&mut self, id: EntityId) -> Result<bool, Error> {
        let here = self.body(id)?.motion.end(self.paths()).place();
        let body = self.body_mut(id)?;
        if body.carried_by.take().is_none() {
            return Ok(false);
        }
        body.jump(here);
        if let Some(free) = &mut body.free {
            (free.velocity, free.spin) = (Vec3::ZERO, Vec3::ZERO);
        }
        Ok(true)
    }
}
