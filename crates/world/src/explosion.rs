// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What does damage, and to whom.

use crate::{
    Burst, Effect, EntityId, Error, Explosion, PlayerHit, PlayerId, ProjectileId, Reached, Sound,
    World,
};
use glam::Vec3;
use std::mem;

/// Hits that count in one step, and hits at players that wait for logic. It bounds what
/// logic has to look at.
pub(crate) const MAX_HITS: usize = 1024;
/// Players whose hits at one entity wait for its logic, which may never ask.
pub(crate) const MAX_SHOOTERS: usize = 256;
/// The speed that an explosion gives to whoever is in its middle, in metres a second.
const PUSH: f32 = 8.0;
/// How far its sound reaches, in metres, and how much further than its damage it is
/// felt.
const HEARD: f32 = 100.0;
const FELT: f32 = 4.0;
/// How far its pieces fly, as a part of its radius.
const SEEN: f32 = 0.45;

/// Someone or something was hit in a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub target: Target,
    pub damage: f32,
    /// Who is behind it. They may have left.
    pub by: Option<PlayerId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Player(PlayerId),
    Entity(EntityId),
}

/// What hits have done to an entity since its logic asked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blow {
    pub damage: f32,
    /// Speed that it gets, in metres a second.
    pub push: Vec3,
}

/// For showing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exploded {
    pub id: ProjectileId,
    /// When, in ticks, and 256ths of a tick beyond.
    pub tick: u32,
    pub part: u8,
    pub place: Vec3,
}

impl World {
    /// Hits an entity. Its logic can ask with [`take_blow`](Self::take_blow), or with
    /// [`take_strike`](Self::take_strike) for who did it.
    pub fn strike(&mut self, id: EntityId, damage: f32, push: Vec3, by: Option<PlayerId>) {
        if self.hits.len() >= MAX_HITS {
            return;
        }
        let Ok(entity) = self.entity_mut(id) else {
            return;
        };
        entity.blow.damage = (entity.blow.damage + damage).min(f32::MAX);
        entity.blow.push = (entity.blow.push + push).clamp_length_max(crate::MAX_PUSH);
        // What the same one did before, and logic has not asked for, is added.
        for list in [&mut entity.shots, &mut entity.strikes] {
            match list.iter_mut().find(|(other, _)| *other == by) {
                Some((_, before)) => *before = (*before + damage).min(f32::MAX),
                None => {
                    if list.len() == MAX_SHOOTERS {
                        list.remove(0);
                    }
                    list.push((by, damage));
                }
            }
        }
        let target = Target::Entity(id);
        self.hits.push(Hit { target, damage, by });
    }

    /// Hits a player. They get the push at the end of this step.
    pub fn strike_player(&mut self, id: PlayerId, damage: f32, push: Vec3, by: Option<PlayerId>) {
        if self.hits.len() < MAX_HITS && self.push_player(id, push) {
            self.hit_player(PlayerHit {
                victim: id,
                shooter: by,
                damage,
                part: "body",
            });
        }
    }

    /// Whom and what something hit since the last step began.
    pub fn hits(&self) -> &[Hit] {
        &self.hits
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

    /// What hits have done to this entity since the last call. `None` if there were none.
    pub fn take_blow(&mut self, id: EntityId) -> Result<Option<Blow>, Error> {
        let blow = mem::take(&mut self.entity_mut(id)?.blow);
        Ok((blow != Blow::default()).then_some(blow))
    }

    /// What exploded since the last step began.
    pub fn explosions(&self) -> &[Exploded] {
        &self.explosions
    }

    /// `parts` is the time in 256ths of a tick.
    pub(crate) fn explode(
        &mut self,
        id: ProjectileId,
        parts: u64,
        place: Vec3,
        explosion: &Explosion,
        by: Option<PlayerId>,
    ) {
        let radius = explosion.radius;
        self.explosions.push(Exploded {
            id,
            tick: (parts / 256) as u32,
            part: (parts % 256) as u8,
            place,
        });
        if let Ok(burst) = Burst::new(place, radius * SEEN, &[]) {
            self.burst(burst);
        }
        for Reached { who, share, way } in self.reach_players(place, radius, None) {
            // Upwards, or the ground would stop most of it at once.
            let push = (way + Vec3::Z * 0.5).normalize_or_zero() * PUSH * share;
            self.strike_player(who, explosion.damage * share, push, by);
            let seconds = 0.4 * share + 0.1;
            if let Ok(flash) = Effect::flash([255, 220, 170], seconds) {
                self.show(flash, Some(who));
            }
        }
        for Reached { who, share, way } in self.reach_entities(place, radius, None) {
            self.strike(who, explosion.damage * share, way * PUSH * share, by);
        }
        let shake = Effect::shake(place, 3.0, 0.8, radius * FELT);
        if let Ok(shake) = shake {
            self.show(shake, None);
        }
        let sound = explosion.sound.as_ref();
        if let Some(Ok(sound)) = sound.map(|name| Sound::new(name, place, HEARD)) {
            self.play_sound(sound);
        }
    }
}
