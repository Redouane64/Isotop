// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::makes_sound;
use glam::Vec3;
use map_api::{Entity, MAX_COORDINATE, Map, VolumeKind};
use paths::Path;
use std::f64::consts::PI;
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
    /// An index into `Map::volumes`.
    Force(usize),
    /// An index into `Map::models`. Its file is missing or broken, so nothing else shows it.
    Model(usize),
    Sun,
    /// An index into `Map::paths`.
    Path(usize),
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
    /// Wind, a conveyor, a jump pad or other gravity.
    Force,
    Path,
    /// A model that can't be shown.
    Model,
    /// Any other entity.
    Entity,
}

impl Kind {
    pub const ALL: [Self; 11] = [
        Self::Light,
        Self::Spotlight,
        Self::Sun,
        Self::PlayerStart,
        Self::Sound,
        Self::Area,
        Self::Ladder,
        Self::Force,
        Self::Path,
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
            Self::Force => "Forces",
            Self::Path => "Paths",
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

    /// Whether it is an area. A path is none, however far it goes.
    pub fn has_size(&self) -> bool {
        self.bounds.0 != self.bounds.1 && !matches!(self.thing, Thing::Path(_))
    }

    /// What shows where it goes, and where people can click it too: the edges of an area,
    /// or a path with its arrows.
    pub fn edges(&self, map: &Map) -> Vec<[Vec3; 2]> {
        match self.thing {
            Thing::Path(i) => path_lines(&map.paths[i].path),
            _ if self.has_size() => box_edges(self.bounds).collect(),
            _ => Vec::new(),
        }
    }

    /// `types` say what the properties of an entity are for, so that a new type needs
    /// nothing else: one with a text called `sound` or `track` makes a sound.
    pub fn kind(&self, map: &Map, types: &EntityTypes) -> Kind {
        match self.thing {
            Thing::Light(i) if map.lights[i].cone.is_some() => Kind::Spotlight,
            Thing::Light(_) => Kind::Light,
            Thing::Spawn(_) => Kind::PlayerStart,
            Thing::Ladder(_) => Kind::Ladder,
            Thing::Force(_) => Kind::Force,
            Thing::Model(_) => Kind::Model,
            Thing::Sun => Kind::Sun,
            Thing::Path(_) => Kind::Path,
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

/// All lights, player starts, ladders, forces, paths, the sun, models without a file that
/// works, and entities that have a place but no shapes. The sun has no place, so it hangs
/// where someone at the first player start sees it in the sky.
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
    let volumes = map.volumes.iter().enumerate();
    let volumes = volumes.filter_map(|(i, volume)| {
        let thing = match volume.kind {
            VolumeKind::Ladder { .. } => Thing::Ladder(i),
            VolumeKind::Force(_) => Thing::Force(i),
            VolumeKind::Water { .. } => return None,
        };
        Some(Mark {
            thing,
            line: volume.line,
            bounds: (volume.min, volume.max),
        })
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
    let paths = map.paths.iter().enumerate();
    let paths = paths.map(|(i, named)| {
        let places = named.path.points().iter().map(|point| point.place);
        let low = places.clone().reduce(Vec3::min).unwrap_or_default();
        let high = places.reduce(Vec3::max).unwrap_or_default();
        Mark {
            thing: Thing::Path(i),
            line: named.line,
            bounds: (low, high),
        }
    });
    let own = lights.chain(spawns).chain(volumes).chain(models).chain(sun);
    own.chain(paths).chain(entities).collect()
}

/// A bend has one straight line for each such part of a circle, in radians.
const PIECE: f64 = PI / 36.0;
/// How far the arrows are apart, in metres. Long paths have at most so many.
const BETWEEN: f64 = 4.0;
const MAX_ARROWS: f64 = 64.0;
/// How long the lines of their ends are, in metres.
const HEAD: [f64; 2] = [0.1, 0.5];

/// A path as people see it: the real curve, with arrows for where it leads.
pub fn path_lines(path: &Path) -> Vec<[Vec3; 2]> {
    let mut lines = Vec::new();
    for part in path.parts() {
        let pieces = part.bend.map_or(1.0, |bend| (bend.angle / PIECE).ceil());
        let at = |i: f64| path.at(part.start + part.length * i / pieces).place;
        let mut last = at(0.0);
        for i in 1..=pieces as usize {
            let next = at(i as f64);
            lines.push([last, next]);
            last = next;
        }
    }
    let length = path.length();
    let count = (length / BETWEEN).round().clamp(1.0, MAX_ARROWS);
    let size = (length / 30.0).clamp(HEAD[0], HEAD[1]) as f32;
    for i in 0..count as usize {
        let spot = path.at(length * (i as f64 + 0.5) / count);
        let (side, up) = spot.direction.any_orthonormal_pair();
        // In two planes, so that they can be seen from every side.
        for aside in [side, -side, up, -up] {
            let end = spot.place + (aside * 0.5 - spot.direction) * size;
            lines.push([spot.place, end]);
        }
    }
    lines
}

/// The twelve edges of a box.
pub fn box_edges((min, max): (Vec3, Vec3)) -> impl Iterator<Item = [Vec3; 2]> {
    (0..12).map(move |i| {
        let axis = i / 4;
        let mut start = min;
        for (side, other) in [(axis + 1) % 3, (axis + 2) % 3].into_iter().enumerate() {
            if i >> side & 1 == 1 {
                start[other] = max[other];
            }
        }
        let mut end = start;
        end[axis] = max[axis];
        [start, end]
    })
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
