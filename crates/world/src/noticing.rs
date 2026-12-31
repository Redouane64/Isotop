// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, PlayerId, World, world::Entity};
use glam::Vec3;
use physics_api::{Bounds, Motion};

/// How close a player has to come to touch something, in metres.
const REACH: f32 = 0.05;

/// What an entity has been told about, so that it hears of everything once.
#[derive(Default)]
pub(crate) struct Noticed {
    pub start: bool,
    pub arrival: Option<Motion>,
    pub touching: Vec<PlayerId>,
    pub riding: Vec<PlayerId>,
}

/// What an entity can notice without looking at every step. Each function compares
/// what is now with what it told before, so nothing is missed by logic that could
/// not run for a while.
impl World {
    /// True for the first call only.
    pub fn take_start(&mut self, id: EntityId) -> Result<bool, Error> {
        let noticed = &mut self.entity_mut(id)?.noticed;
        Ok(!std::mem::replace(&mut noticed.start, true))
    }

    /// Whether its shapes have come to the end of a motion, also of one that led
    /// nowhere. True once for each motion that takes time.
    pub fn take_arrival(&mut self, id: EntityId) -> Result<bool, Error> {
        let Ok(body) = self.body(id) else {
            return Ok(false);
        };
        let motion = body.motion;
        if motion.path().is_none() || !motion.has_arrived(self.tick()) {
            return Ok(false);
        }
        let told = self.entity_mut(id)?.noticed.arrival.replace(motion);
        Ok(told != Some(motion))
    }

    /// The next player who has come into the box around its shapes, or
    /// very close to it. They then count as its user.
    pub fn take_touch(&mut self, id: EntityId) -> Result<Option<PlayerId>, Error> {
        let touching = self.touching(id);
        self.take_new(id, touching, |noticed| &mut noticed.touching)
    }

    /// The next one of its [`riders`](Self::riders) who was none before. They then
    /// count as its user.
    pub fn take_rider(&mut self, id: EntityId) -> Result<Option<PlayerId>, Error> {
        let riders = self.riders(id);
        self.take_new(id, riders, |noticed| &mut noticed.riding)
    }

    /// The players who stand on its shapes.
    pub fn riders(&self, id: EntityId) -> Vec<PlayerId> {
        let (Ok(body), Some(physics)) = (self.body(id), &self.physics) else {
            return Vec::new();
        };
        let look = |player| physics.borrow().ridden(&self.player(player)?.state);
        let ridden = |player| match &self.ridden {
            Some(known) => *known
                .borrow_mut()
                .entry(player)
                .or_insert_with(|| look(player)),
            None => look(player),
        };
        let mut near = self.touching(id);
        near.retain(|player| ridden(*player) == Some(body.mover));
        near
    }

    fn touching(&self, id: EntityId) -> Vec<PlayerId> {
        let Some(body) = self.body(id).ok().filter(|body| body.is_touchable()) else {
            return Vec::new();
        };
        let place = body.motion.at(self.tick());
        let area = Bounds {
            min: body.bounds.min + place - Vec3::splat(REACH),
            max: body.bounds.max + place + Vec3::splat(REACH),
        };
        self.players()
            .iter()
            .filter(|player| player.state.bounds().overlaps(&area))
            .map(|player| player.id)
            .collect()
    }

    fn take_new(
        &mut self,
        id: EntityId,
        now: Vec<PlayerId>,
        told: fn(&mut Noticed) -> &mut Vec<PlayerId>,
    ) -> Result<Option<PlayerId>, Error> {
        let Entity { noticed, user, .. } = self.entity_mut(id)?;
        let told = told(noticed);
        told.retain(|player| now.contains(player));
        let new = now.into_iter().find(|player| !told.contains(player));
        if new.is_some() {
            told.extend(new);
            *user = new;
        }
        Ok(new)
    }

    /// Something else than its own logic has changed a property.
    pub fn mark_changed(&mut self, id: EntityId) -> Result<(), Error> {
        self.entity_mut(id)?.changed = true;
        Ok(())
    }

    /// Whether [`mark_changed`](Self::mark_changed) was called since the last call
    /// of this.
    pub fn take_change(&mut self, id: EntityId) -> Result<bool, Error> {
        Ok(std::mem::take(&mut self.entity_mut(id)?.changed))
    }
}
