// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where entities are when a game of `run-game` ends.

use crate::maps::rounded;
use glam::Vec3;
use physics_api::Way;
use schemars::JsonSchema;
use serde::Serialize;
use world::{EntityId, World};

/// Entities with the same name that are listed.
const MAX_OF_A_NAME: usize = 8;

#[derive(Serialize, JsonSchema)]
pub struct EntityPlace {
    /// The name that was asked for.
    name: String,
    /// True if nothing has this name at the end.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    missing: bool,
    /// The middle of the box around its shapes, in metres. Nothing without shapes.
    position: Option<[f64; 3]>,
    /// How far it is turned to the left from how the map puts it, seen from above, in
    /// degrees. Missing if it is not turned.
    #[serde(skip_serializing_if = "Option::is_none")]
    turn: Option<f64>,
    /// The path that it follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    /// How far along that path it is, in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    distance: Option<f64>,
}

/// The middle of the box around the shapes of an entity, where it is now. `None` without
/// shapes.
pub fn middle(world: &World, id: EntityId) -> Option<Vec3> {
    let (body, pose) = (world.body(id).ok()?, world.pose(id).ok()?);
    Some(pose.apply((body.bounds.min + body.bounds.max) / 2.0))
}

/// Of every entity with one of these names, in their order.
pub fn places(world: &World, names: &[String]) -> Vec<EntityPlace> {
    let mut places = Vec::new();
    for name in names {
        let nowhere = || EntityPlace {
            name: name.clone(),
            missing: false,
            position: None,
            turn: None,
            path: None,
            distance: None,
        };
        let before = places.len();
        for id in world.find(name).take(MAX_OF_A_NAME) {
            let Ok((body, pose)) = world.body(id).and_then(|body| Ok((body, world.pose(id)?)))
            else {
                places.push(nowhere());
                continue;
            };
            let round = |n: f64| (n * 100.0).round() / 100.0;
            let follow = match body.motion.way() {
                Way::Follow(follow) => Some(follow.path),
                _ => None,
            };
            places.push(EntityPlace {
                position: middle(world, id).map(rounded),
                turn: (pose.is_turned()).then(|| round(f64::from(pose.yaw().to_degrees()))),
                path: follow.map(|path| world.paths().name(path).into()),
                distance: follow.and_then(|path| world.distance_on(id, path).ok().map(round)),
                ..nowhere()
            });
        }
        if places.len() == before {
            places.push(EntityPlace {
                missing: true,
                ..nowhere()
            });
        }
    }
    places
}
