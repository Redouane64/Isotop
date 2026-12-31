// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use map_api::{Entity, MAX_COORDINATE, Map};
use world::parse_vector;

/// Something in a map that has a place but no shapes. The views show a small mark
/// there, and tools can select it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub thing: Thing,
    /// Where it is in the file, if the file has lines.
    pub line: Option<usize>,
    /// Its lowest and its highest corner, which are the same if it has no size.
    pub bounds: (Vec3, Vec3),
}

/// What it is, by its index in the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Light(usize),
    Spawn(usize),
    Entity(usize),
}

impl Mark {
    pub fn middle(&self) -> Vec3 {
        (self.bounds.0 + self.bounds.1) / 2.0
    }
}

/// All lights, player starts, and entities that have a place but no shapes.
pub fn marks(map: &Map) -> Vec<Mark> {
    let mut has_shapes = vec![false; map.entities.len()];
    for mover in &map.movers {
        has_shapes[mover.entity] = true;
    }
    let lights = map.lights.iter().enumerate().map(|(i, light)| Mark {
        thing: Thing::Light(i),
        line: light.line,
        bounds: (light.position, light.position),
    });
    let spawns = map.spawns.iter().enumerate().map(|(i, spawn)| Mark {
        thing: Thing::Spawn(i),
        line: spawn.line,
        bounds: (spawn.position, spawn.position),
    });
    let entities = map.entities.iter().enumerate();
    let entities = entities.filter(|(i, _)| !has_shapes[*i]);
    let entities = entities.filter_map(|(i, entity)| {
        Some(Mark {
            thing: Thing::Entity(i),
            line: entity.line,
            bounds: place(entity)?,
        })
    });
    lights.chain(spawns).chain(entities).collect()
}

/// Where an entity without shapes says it is: an area, or a single point.
/// Nobody has checked its properties yet.
pub fn place(entity: &Entity) -> Option<(Vec3, Vec3)> {
    let vector = |wanted: &str| {
        let mut properties = entity.properties.iter();
        let (_, text) = properties.find(|(name, _)| name == wanted)?;
        let is_near = |p: &Vec3| p.abs().cmple(Vec3::splat(MAX_COORDINATE)).all();
        parse_vector(text).filter(is_near)
    };
    if let Some(origin) = vector("origin") {
        return Some((origin, origin));
    }
    let (a, b) = (vector("min")?, vector("max")?);
    Some((a.min(b), a.max(b)))
}
