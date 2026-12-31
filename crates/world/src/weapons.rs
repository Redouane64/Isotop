// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::explosion::{Hit, MAX_HITS, Target};
use crate::{EntityId, Error, Item, PlayerId, World};
use std::collections::{BTreeMap, VecDeque};

/// A shot or a blow that hit a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerHit {
    pub victim: PlayerId,
    /// `None` if no player is behind it. They may have left.
    pub shooter: Option<PlayerId>,
    pub damage: f32,
    /// Of the body, such as `head`, or `body` if it was no single part.
    pub part: &'static str,
}

/// The last hits at players. Each has a number, so that every entity can hear of
/// each once.
#[derive(Default)]
pub(crate) struct Hits {
    pub last: VecDeque<PlayerHit>,
    /// How many there have ever been.
    pub count: u64,
}

/// The program that runs the world decides when a weapon fires and what it hits. The
/// world knows who has which one, and tells logic about hits.
impl World {
    /// The weapons that there are, and what a player holds with each. The program that
    /// runs the world calls this once.
    pub fn set_weapons(&mut self, weapons: BTreeMap<String, Item>) {
        self.weapons = weapons;
    }

    /// Gives a player a weapon, with all that belongs to it at the start, instead of
    /// the one from before. `None` takes that away.
    pub fn arm(&mut self, player: PlayerId, weapon: Option<&str>) -> Result<(), Error> {
        match weapon {
            Some(name) => {
                let item = self.weapons.get(name).cloned();
                let item = item.ok_or_else(|| Error::UnknownWeapon(name.into()))?;
                self.armed.insert(player, name.into());
                self.hold(player, Some(item));
            }
            None => {
                if self.armed.remove(&player).is_some() {
                    self.hold(player, None);
                }
            }
        }
        self.armings.push(player);
        Ok(())
    }

    pub fn weapon(&self, player: PlayerId) -> Option<&str> {
        self.armed.get(&player).map(String::as_str)
    }

    /// Whose weapon was given or taken away since the last step began.
    pub fn armings(&self) -> &[PlayerId] {
        &self.armings
    }

    /// The next player who hit this entity since its logic asked, and how much damage
    /// that did. They then count as its user. `None` instead of a player is for all
    /// hits that nobody is behind.
    pub fn take_shot(&mut self, id: EntityId) -> Result<Option<(Option<PlayerId>, f32)>, Error> {
        let entity = self.entity_mut(id)?;
        if entity.shots.is_empty() {
            return Ok(None);
        }
        let shot = entity.shots.remove(0);
        entity.user = shot.0.or(entity.user);
        Ok(Some(shot))
    }

    /// How many players [`take_shot`](Self::take_shot) can still tell about.
    pub fn shots_waiting(&self, id: EntityId) -> Result<usize, Error> {
        Ok(self.entity(id)?.shots.len())
    }

    /// Tells every entity whose logic asks.
    pub fn hit_player(&mut self, hit: PlayerHit) {
        if self.hits.len() >= MAX_HITS {
            return;
        }
        self.hits.push(Hit {
            target: Target::Player(hit.victim),
            damage: hit.damage,
            by: hit.shooter,
        });
        if self.player_hits.last.len() == MAX_HITS {
            self.player_hits.last.pop_front();
        }
        self.player_hits.last.push_back(hit);
        self.player_hits.count += 1;
    }

    /// The next hit at any player that this entity has not heard of, among the last
    /// 1024 since it was created.
    pub fn take_player_hit(&mut self, id: EntityId) -> Result<Option<PlayerHit>, Error> {
        let first = self.player_hits.count - self.player_hits.last.len() as u64;
        let heard = self.entity(id)?.hits_heard.max(first);
        let hit = self.player_hits.last.get((heard - first) as usize).copied();
        self.entity_mut(id)?.hits_heard = heard + u64::from(hit.is_some());
        Ok(hit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explosion::MAX_SHOOTERS;
    use crate::{EntityType, EntityTypes};
    use glam::Vec3;
    use std::time::Duration;

    const A: PlayerId = PlayerId::from_bits(1);
    const B: PlayerId = PlayerId::from_bits(2);

    fn world() -> World {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("target", "")).unwrap();
        World::new(types, Duration::from_millis(10))
    }

    #[test]
    fn a_weapon_comes_with_its_model() {
        let mut world = world();
        let pistol = Item::new("gun").unwrap();
        world.set_weapons([("pistol".into(), pistol.clone())].into());
        world.arm(A, Some("pistol")).unwrap();
        assert_eq!(world.held(A), Some(&pistol));
        assert!(world.arm(A, Some("bazooka")).is_err());
        assert_eq!(world.weapon(A), Some("pistol"));
        assert_eq!(world.armings(), [A]);
        world.arm(A, None).unwrap();
        assert_eq!((world.weapon(A), world.held(A)), (None, None));
        // What is no weapon stays.
        world.hold(A, Some(pistol.clone()));
        world.arm(A, None).unwrap();
        assert_eq!(world.held(A), Some(&pistol));
    }

    #[test]
    fn an_entity_hears_once_who_shot_it() {
        let mut world = world();
        let id = world.create("target").unwrap();
        for (player, damage) in [(Some(A), 1.0), (None, 4.0), (Some(B), 5.0), (Some(A), 2.0)] {
            world.strike(id, damage, Vec3::ZERO, player);
        }
        assert_eq!(world.take_shot(id), Ok(Some((Some(A), 3.0))));
        assert_eq!(world.take_shot(id), Ok(Some((None, 4.0))));
        assert_eq!(world.take_shot(id), Ok(Some((Some(B), 5.0))));
        assert_eq!(world.take_shot(id), Ok(None));
        // Whoever asks for strikes hears the same, whether or not someone took the shots.
        assert_eq!(world.strikes_waiting(id), Ok(3));
        assert_eq!(world.take_strike(id), Ok(Some((Some(A), 3.0))));
        assert_eq!(world.take_strike(id), Ok(Some((None, 4.0))));
        assert_eq!(world.take_strike(id), Ok(Some((Some(B), 5.0))));
        assert_eq!(world.take_strike(id), Ok(None));
    }

    #[test]
    fn every_entity_hears_of_each_hit_since_it_was_created() {
        let mut world = world();
        let hit = |damage| PlayerHit {
            victim: A,
            shooter: Some(B),
            damage,
            part: "head",
        };
        let old = world.create("target").unwrap();
        world.hit_player(hit(1.0));
        let new = world.create("target").unwrap();
        world.hit_player(hit(2.0));
        for (id, expected) in [(old, &[1.0, 2.0][..]), (new, &[2.0])] {
            for damage in expected {
                assert_eq!(world.take_player_hit(id), Ok(Some(hit(*damage))));
            }
            assert_eq!(world.take_player_hit(id), Ok(None));
        }
        // None of a single step is lost.
        world.step();
        for i in 0..MAX_HITS + 3 {
            world.hit_player(hit(i as f32));
        }
        assert_eq!(world.hits().len(), MAX_HITS);
        assert_eq!(world.take_player_hit(old), Ok(Some(hit(0.0))));
        world.step();
        world.hit_player(hit(7.0));
        assert_eq!(world.take_player_hit(new), Ok(Some(hit(1.0))));
    }

    #[test]
    fn who_shot_long_ago_is_forgotten() {
        let mut world = world();
        let id = world.create("target").unwrap();
        for player in 0..5000 {
            world.strike(id, 1.0, Vec3::ZERO, Some(PlayerId::from_bits(player)));
            world.step();
        }
        let mut last = Vec::new();
        while let Some((player, _)) = world.take_shot(id).unwrap() {
            last.push(player.unwrap());
        }
        assert_eq!(last.len(), MAX_SHOOTERS);
        assert_eq!(last.last(), Some(&PlayerId::from_bits(4999)));
    }
}
