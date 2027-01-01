// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::makes_sound;
use glam::Vec3;
use map_api::{Entity, MAX_COORDINATE, Map, VolumeKind};
use world::{EntityTypes, parse_vector};

/// Something in a map that has a place but that players can't see. The views show a
/// small mark there, and tools can select it if it has a line.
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
    /// An index into `Map::volumes`.
    Ladder(usize),
    /// An index into `Map::models`. Its file is missing or broken, so nothing else shows it.
    Model(usize),
    Sun,
}

/// What a mark looks like. People can hide each kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Light,
    Spotlight,
    Sun,
    PlayerStart,
    Sound,
    /// An entity with a size, such as a trigger.
    Area,
    Ladder,
    /// A model that can't be shown.
    Model,
    /// Any other entity.
    Entity,
}

impl Kind {
    pub const ALL: [Self; 9] = [
        Self::Light,
        Self::Spotlight,
        Self::Sun,
        Self::PlayerStart,
        Self::Sound,
        Self::Area,
        Self::Ladder,
        Self::Model,
        Self::Entity,
    ];

    /// What people read, and what the settings of a project call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Lights",
            Self::Spotlight => "Spotlights",
            Self::Sun => "Sun",
            Self::PlayerStart => "Player starts",
            Self::Sound => "Sounds",
            Self::Area => "Areas",
            Self::Ladder => "Ladders",
            Self::Model => "Broken models",
            Self::Entity => "Other entities",
        }
    }
}

/// How far the mark of the sun is from the eyes at the first player start.
const TO_SUN: f32 = 4.0;
/// About how high the eyes of a player are.
const EYES: f32 = 1.6;

/// Which marks people see in the 3D view.
pub trait VisibleMarks {
    fn shows(&self, mark: &Mark) -> bool;
}

/// All of them, for tests.
impl VisibleMarks for () {
    fn shows(&self, _: &Mark) -> bool {
        true
    }
}

impl Mark {
    pub fn middle(&self) -> Vec3 {
        (self.bounds.0 + self.bounds.1) / 2.0
    }

    pub fn has_size(&self) -> bool {
        self.bounds.0 != self.bounds.1
    }

    /// `types` say what the properties of an entity are for, so that a new type needs
    /// nothing else: one with a text called `sound` or `track` makes a sound.
    pub fn kind(&self, map: &Map, types: &EntityTypes) -> Kind {
        match self.thing {
            Thing::Light(i) if map.lights[i].cone.is_some() => Kind::Spotlight,
            Thing::Light(_) => Kind::Light,
            Thing::Spawn(_) => Kind::PlayerStart,
            Thing::Ladder(_) => Kind::Ladder,
            Thing::Model(_) => Kind::Model,
            Thing::Sun => Kind::Sun,
            Thing::Entity(_) if self.has_size() => Kind::Area,
            Thing::Entity(i) => {
                let known = types.get(&map.entities[i].type_name);
                match known.is_some_and(makes_sound) {
                    true => Kind::Sound,
                    false => Kind::Entity,
                }
            }
        }
    }
}

/// All lights, player starts, ladders, the sun, models without a file that works, and
/// entities that have a place but no shapes. The sun has no place, so it hangs where someone at the first player start
/// sees it in the sky.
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
    let ladders = map.volumes.iter().enumerate();
    let ladders = ladders.filter(|(_, volume)| matches!(volume.kind, VolumeKind::Ladder { .. }));
    let ladders = ladders.map(|(i, volume)| Mark {
        thing: Thing::Ladder(i),
        line: volume.line,
        bounds: (volume.min, volume.max),
    });
    let sun = map.sun.zip(map.spawns.first()).map(|(sun, spawn)| {
        let at = spawn.position + Vec3::Z * EYES - sun.direction * TO_SUN;
        Mark {
            thing: Thing::Sun,
            line: None,
            bounds: (at, at),
        }
    });
    let models = map.models.iter().enumerate();
    let models = models.filter(|(_, model)| model.shape.is_none());
    let models = models.map(|(i, model)| Mark {
        thing: Thing::Model(i),
        line: model.line,
        bounds: (model.position, model.position),
    });
    let own = lights.chain(spawns).chain(ladders).chain(models).chain(sun);
    own.chain(entities).collect()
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
    if let Some(origin) = vector("origin").or_else(|| vector("at")) {
        return Some((origin, origin));
    }
    let (a, b) = (vector("min")?, vector("max")?);
    Some((a.min(b), a.max(b)))
}
