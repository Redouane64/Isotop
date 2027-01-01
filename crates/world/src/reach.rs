// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Whom and what is near a place, with nothing in between.

use crate::{EntityId, PlayerId, World};
use glam::Vec3;
use physics_api::{Bounds, Physics, Pose};

/// Lines that are followed in one step to find out what is behind something. One through
/// a map with many shapes takes up to 20 microseconds.
const MAX_LINES: usize = 1024;
/// How far inside a body a line ends that looks for it.
const INSIDE: f32 = 0.02;

/// Someone or something within a radius around a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reached<T> {
    pub who: T,
    /// From 1 for a body at the place to 0 at the radius.
    pub share: f32,
    /// From the place to the middle of the body, with a length of 1.
    pub way: Vec3,
}

impl World {
    /// The players whose bodies are within a radius and not behind shapes, the nearest
    /// first. `through` is an entity whose shapes hide nothing.
    ///
    /// Only so many lines are followed in a step, for this and
    /// [`reach_entities`](Self::reach_entities) together. Then nobody else is found.
    pub fn reach_players(
        &mut self,
        place: Vec3,
        radius: f32,
        through: Option<EntityId>,
    ) -> Vec<Reached<PlayerId>> {
        let players = self.players().iter();
        let bodies = players.map(|player| (player.id, player.state.bounds(), Pose::HOME));
        let bodies = bodies.collect();
        self.reached(place, radius, bodies, |_| [through, None])
    }

    /// The same for entities with shapes. Their own shapes never hide them.
    pub fn reach_entities(
        &mut self,
        place: Vec3,
        radius: f32,
        through: Option<EntityId>,
    ) -> Vec<Reached<EntityId>> {
        let bodies = self.by_mover.values().filter_map(|id| {
            let body = self.body(*id).ok().filter(|body| body.is_touchable())?;
            Some((*id, body.bounds, self.pose(*id).ok()?))
        });
        let bodies = bodies.collect();
        self.reached(place, radius, bodies, |id| [through, Some(id)])
    }

    /// The boxes of bodies are where the map puts them, because they fit something turned
    /// only there. `passes` tells through which entities a look at someone goes.
    fn reached<T: Copy>(
        &mut self,
        place: Vec3,
        radius: f32,
        bodies: Vec<(T, Bounds, Pose)>,
        passes: impl Fn(T) -> [Option<EntityId>; 2],
    ) -> Vec<Reached<T>> {
        let near = bodies.into_iter().filter_map(|(who, body, pose)| {
            let share = share(pose.undo(place), radius, &body);
            (share > 0.0).then_some((share, who, body, pose))
        });
        let mut near: Vec<_> = near.collect();
        // The nearest first, because there can be more than `MAX_LINES` allows.
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut lines = self.lines;
        let physics = self.physics();
        let mut found = Vec::new();
        for (share, who, body, pose) in near {
            let passes = passes(who);
            let mut is_open = |to: &Vec3| match &physics {
                Some(physics) => self.is_open(&***physics, place, *to, passes, &mut lines),
                None => true,
            };
            let looks = looks(pose.undo(place), &body).map(|to| pose.apply(to));
            if looks.iter().any(&mut is_open) {
                let middle = pose.apply((body.min + body.max) / 2.0);
                let way = (middle - place).normalize_or(Vec3::Z);
                found.push(Reached { who, share, way });
            }
        }
        drop(physics);
        self.lines = lines;
        found
    }

    /// Whether nothing but the shapes of these entities is on a straight line.
    fn is_open(
        &self,
        physics: &dyn Physics,
        mut from: Vec3,
        to: Vec3,
        passes: [Option<EntityId>; 2],
        lines: &mut usize,
    ) -> bool {
        while *lines < MAX_LINES {
            *lines += 1;
            let by = to - from;
            let Some(hit) = physics.trace(from, by) else {
                return true;
            };
            let entity = hit.mover.and_then(|mover| self.entity_of(mover));
            if entity.is_none() || !passes.contains(&entity) {
                return false;
            }
            // On from a little inside it, because a line passes through what it starts in.
            let passed = by.length() * hit.share + INSIDE;
            if passed >= by.length() {
                return true;
            }
            from += by.normalize_or_zero() * passed;
        }
        false
    }
}

/// Where to look for a body. The upper and the lower part can look over or under
/// something.
fn looks(place: Vec3, body: &Bounds) -> [Vec3; 4] {
    let middle = (body.min + body.max) / 2.0;
    let nearest = place.clamp(body.min, body.max);
    let inside = ((body.max - body.min) / 2.0).min(Vec3::splat(INSIDE));
    let (min, max) = (body.min + inside, body.max - inside);
    [
        nearest.clamp(min, max),
        middle,
        middle.with_z(min.z),
        middle.with_z(max.z),
    ]
}

/// How near a body is, from 0 to 1.
fn share(place: Vec3, radius: f32, body: &Bounds) -> f32 {
    let nearest = place.clamp(body.min, body.max);
    (1.0 - nearest.distance(place) / radius).max(0.0)
}
