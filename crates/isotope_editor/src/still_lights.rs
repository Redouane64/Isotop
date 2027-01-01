// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The lights that entities give in a map as it was made, without running the game.

use crate::play::TICK;
use game_client::carried_lights::HeardLight;
use glam::{Quat, Vec3};
use map_api::Map;
use physics_api::Pose;
use world::{Carrier, EntityTypes, Light, MAX_FLASHES, MAX_LIGHTS, World};

/// The light of an entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StillLight {
    light: Light,
    /// Where the map puts what carries it.
    at: Vec3,
    /// Index into `Map::movers`, if that can move.
    mover: Option<usize>,
}

impl StillLight {
    pub fn moves(&self) -> bool {
        self.mover.is_some()
    }

    /// As it shines while the movers are at `poses`. Those after the end of the list are
    /// where the map puts them.
    pub fn heard(&self, poses: &[Pose]) -> Option<HeardLight> {
        let pose = self.mover.and_then(|mover| poses.get(mover));
        let place = match pose {
            Some(pose) if pose.is_gone() => return None,
            Some(pose) => (pose.apply(self.at), pose.turn()),
            None => (self.at, Quat::IDENTITY),
        };
        Some(HeardLight::new(&self.light, place, 1.0))
    }
}

/// Of a world that was just made of a map. Entities with wrong values give no light, and no
/// more shine than a game would allow.
pub fn still_lights(world: &World) -> Vec<StillLight> {
    let lights = world.ids().filter_map(|id| {
        let (carrier, light) = world.light_at_rest(id).ok()??;
        let (at, mover) = match carrier {
            Carrier::Place(at) => (at, None),
            Carrier::Entity(id) => {
                let body = world.body(id).ok()?;
                let middle = (body.bounds.min + body.bounds.max) / 2.0;
                (middle, Some(body.mover))
            }
            // No map has them.
            Carrier::Player(_) | Carrier::Flight(_) => return None,
        };
        Some(StillLight { light, at, mover })
    });
    lights.take(MAX_LIGHTS - MAX_FLASHES).collect()
}

/// The same for a map without a world, which is only made if the map may have such lights.
pub fn lights_of(types: &EntityTypes, map: &Map) -> Vec<StillLight> {
    let can_light = |name: &str| types.get(name).is_some_and(|known| known.can_light());
    if !map.entities.iter().any(|e| can_light(&e.type_name)) {
        return Vec::new();
    }
    let mut world = World::new(types.clone(), TICK);
    game_server::create_entities(&mut world, map);
    still_lights(&world)
}
