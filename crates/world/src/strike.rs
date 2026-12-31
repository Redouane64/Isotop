// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Blows to entities. What a blow means is up to the logic of whoever gets it.

use crate::{EntityId, Error, PlayerId, World};
use glam::Vec3;
use std::mem;

/// Blows that count in one step. It bounds what logic has to look at.
const MAX_BLOWS: usize = 1024;
/// Players whose blows to one entity wait for its logic, which may never ask.
pub(crate) const MAX_STRIKERS: usize = 256;

/// What all blows have done to an entity since its logic asked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blow {
    pub strength: f32,
    /// Speed that it gets, in metres a second.
    pub push: Vec3,
}

impl World {
    /// Gives an entity a blow. Its logic can ask with [`take_blow`](Self::take_blow), or
    /// with [`take_strike`](Self::take_strike) for who did it.
    pub fn strike(&mut self, id: EntityId, strength: f32, push: Vec3, by: Option<PlayerId>) {
        if self.blows >= MAX_BLOWS {
            return;
        }
        let Ok(entity) = self.entity_mut(id) else {
            return;
        };
        entity.blow.strength = (entity.blow.strength + strength).min(f32::MAX);
        entity.blow.push = (entity.blow.push + push).clamp_length_max(crate::MAX_PUSH);
        // What the same one did before, and logic has not asked for, is added.
        let strikes = &mut entity.strikes;
        match strikes.iter_mut().find(|(other, _)| *other == by) {
            Some((_, before)) => *before = (*before + strength).min(f32::MAX),
            None => {
                if strikes.len() == MAX_STRIKERS {
                    strikes.remove(0);
                }
                strikes.push((by, strength));
            }
        }
        self.blows += 1;
    }

    /// The next player who struck this entity since its logic asked, and how strongly in
    /// all. They then count as its user. `None` instead of a player is for everything
    /// that nobody is behind.
    pub fn take_strike(&mut self, id: EntityId) -> Result<Option<(Option<PlayerId>, f32)>, Error> {
        let entity = self.entity_mut(id)?;
        if entity.strikes.is_empty() {
            return Ok(None);
        }
        let strike = entity.strikes.remove(0);
        entity.user = strike.0.or(entity.user);
        Ok(Some(strike))
    }

    /// How many players [`take_strike`](Self::take_strike) can still tell about. Logic
    /// that may strike its own entity must take no more than this in one step.
    pub fn strikes_waiting(&self, id: EntityId) -> Result<usize, Error> {
        Ok(self.entity(id)?.strikes.len())
    }

    /// What blows have done to this entity since the last call. `None` if there were none.
    pub fn take_blow(&mut self, id: EntityId) -> Result<Option<Blow>, Error> {
        let blow = mem::take(&mut self.entity_mut(id)?.blow);
        Ok((blow != Blow::default()).then_some(blow))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityType, EntityTypes};
    use std::time::Duration;

    const A: PlayerId = PlayerId::from_bits(1);
    const B: PlayerId = PlayerId::from_bits(2);

    fn world() -> (World, EntityId) {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("target", "")).unwrap();
        let mut world = World::new(types, Duration::from_millis(10));
        let id = world.create("target").unwrap();
        (world, id)
    }

    #[test]
    fn an_entity_hears_once_who_struck_it() {
        let (mut world, id) = world();
        for (player, strength) in [(Some(A), 1.0), (None, 4.0), (Some(B), 5.0), (Some(A), 2.0)] {
            world.strike(id, strength, Vec3::X, player);
        }
        assert_eq!(world.strikes_waiting(id), Ok(3));
        assert_eq!(world.take_strike(id), Ok(Some((Some(A), 3.0))));
        assert_eq!(world.take_strike(id), Ok(Some((None, 4.0))));
        assert_eq!(world.take_strike(id), Ok(Some((Some(B), 5.0))));
        assert_eq!(world.take_strike(id), Ok(None));
        let blow = Blow {
            strength: 12.0,
            push: Vec3::X * 4.0,
        };
        assert_eq!(world.take_blow(id), Ok(Some(blow)));
        assert_eq!(world.take_blow(id), Ok(None));
    }

    #[test]
    fn who_struck_long_ago_is_forgotten() {
        let (mut world, id) = world();
        for player in 0..5000 {
            world.strike(id, 1.0, Vec3::ZERO, Some(PlayerId::from_bits(player)));
            world.step();
        }
        let mut last = Vec::new();
        while let Some((player, _)) = world.take_strike(id).unwrap() {
            last.push(player.unwrap());
        }
        assert_eq!(last.len(), MAX_STRIKERS);
        assert_eq!(last.last(), Some(&PlayerId::from_bits(4999)));
    }

    #[test]
    fn only_so_many_blows_count_in_a_step() {
        let (mut world, id) = world();
        for _ in 0..2 {
            for _ in 0..MAX_BLOWS + 5 {
                world.strike(id, 1.0, Vec3::ZERO, None);
            }
            let blow = world.take_blow(id).unwrap().unwrap();
            assert_eq!(blow.strength, MAX_BLOWS as f32);
            world.step();
        }
    }
}
