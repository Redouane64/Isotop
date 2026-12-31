// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What does damage, and to whom.

use crate::{Effect, EntityId, Error, Explosion, PlayerHit, PlayerId, ProjectileId, Sound, World};
use glam::Vec3;
use physics_api::Bounds;
use std::mem;

/// Hits that count in one step. It bounds what logic has to look at.
const MAX_HITS: usize = 1024;
/// The speed that an explosion gives to whoever is in its middle, in metres a second.
const PUSH: f32 = 8.0;
/// How far its sound reaches, in metres, and how much further than its damage it is
/// felt.
const HEARD: f32 = 100.0;
const FELT: f32 = 4.0;
/// How far inside a body a line ends that looks for it.
const INSIDE: f32 = 0.02;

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
    pub radius: f32,
}

impl World {
    /// Hits an entity. Its logic can ask with [`take_blow`](Self::take_blow), or with
    /// [`take_shot`](Self::take_shot) for who did it.
    pub fn strike(&mut self, id: EntityId, damage: f32, push: Vec3, by: Option<PlayerId>) {
        if self.hits.len() >= MAX_HITS {
            return;
        }
        let Ok(entity) = self.entity_mut(id) else {
            return;
        };
        entity.blow.damage = (entity.blow.damage + damage).min(f32::MAX);
        entity.blow.push = (entity.blow.push + push).clamp_length_max(crate::MAX_PUSH);
        if let Some(player) = by {
            // What the same one did before, and logic has not asked for, is added.
            match entity.shots.iter_mut().find(|(other, _)| *other == player) {
                Some((_, before)) => *before += damage,
                None => entity.shots.push((player, damage)),
            }
        }
        let target = Target::Entity(id);
        self.hits.push(Hit { target, damage, by });
    }

    /// Hits a player. They get the push at the end of this step.
    pub fn strike_player(&mut self, id: PlayerId, damage: f32, push: Vec3, by: Option<PlayerId>) {
        if self.hits.len() < MAX_HITS && self.push_player(id, push) {
            let target = Target::Player(id);
            self.hits.push(Hit { target, damage, by });
            if let Some(shooter) = by {
                self.hit_player(PlayerHit {
                    victim: id,
                    shooter,
                    damage,
                    part: "body",
                });
            }
        }
    }

    /// Whom and what something hit since the last step began.
    pub fn hits(&self) -> &[Hit] {
        &self.hits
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
            radius,
        });
        let players: Vec<(PlayerId, Bounds)> = self
            .players()
            .iter()
            .map(|player| (player.id, player.state.bounds()))
            .collect();
        for (player, body) in players {
            if let Some((share, direction)) = self.reached(place, radius, &body, None) {
                // Upwards, or the ground would stop most of it at once.
                let direction = (direction + Vec3::Z * 0.5).normalize_or_zero();
                let push = direction * PUSH * share;
                self.strike_player(player, explosion.damage * share, push, by);
                let seconds = 0.4 * share + 0.1;
                if let Ok(flash) = Effect::flash([255, 220, 170], seconds) {
                    self.show(flash, Some(player));
                }
            }
        }
        let tick = self.tick();
        let entities: Vec<(EntityId, Bounds)> = self
            .by_mover
            .values()
            .filter_map(|id| {
                let body = self.body(*id).ok()?;
                let by = body.motion.at(tick);
                let (min, max) = (body.bounds.min + by, body.bounds.max + by);
                let is_there = body.is_there && !body.hidden;
                is_there.then_some((*id, Bounds { min, max }))
            })
            .collect();
        for (id, body) in entities {
            if let Some((share, direction)) = self.reached(place, radius, &body, Some(id)) {
                let push = direction * PUSH * share;
                self.strike(id, explosion.damage * share, push, by);
            }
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

    /// How much of an explosion gets to a body, from 0 to 1, and which way it pushes it.
    /// `None` if it is too far away or behind something. `own` is the entity of the body.
    fn reached(
        &self,
        place: Vec3,
        radius: f32,
        body: &Bounds,
        own: Option<EntityId>,
    ) -> Option<(f32, Vec3)> {
        let middle = (body.min + body.max) / 2.0;
        let nearest = place.clamp(body.min, body.max);
        let share = 1.0 - nearest.distance(place) / radius;
        if share <= 0.0 {
            return None;
        }
        let inside = ((body.max - body.min) / 2.0).min(Vec3::splat(INSIDE));
        let (min, max) = (body.min + inside, body.max - inside);
        // The upper and the lower part can look over or under something.
        let points = [
            nearest.clamp(min, max),
            middle,
            middle.with_z(min.z),
            middle.with_z(max.z),
        ];
        let physics = self.physics();
        let is_open = |to: &Vec3| {
            let hit = physics.as_ref().and_then(|p| p.trace(place, *to - place));
            hit.is_none_or(|hit| {
                own.is_some() && hit.mover.and_then(|mover| self.entity_of(mover)) == own
            })
        };
        let is_reached = points.iter().any(is_open);
        is_reached.then(|| (share, (middle - place).normalize_or(Vec3::Z)))
    }
}
