// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is in a map, as data, and the command that lists it. `find.rs` says what is where.

use crate::command_line::wrong;
use crate::find::{Space, corners_of, overlaps};
use crate::links::links;
use crate::maps::{load_parts, rounded};
use crate::play::TICK;
use commands::{Command, Context, Error};
use editor_api::place;
use glam::Vec3;
use map_api::{Brush, Format, Map, PlacedModel, Volume};
use map_text::{kind, read_value, sides, statement, statements};
use modules::Registry;
use project::revision;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Map as Json;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use world::{EntityTypes, Meaning, Role, World, parse_vector};

/// Things that are listed at once.
pub const MAX_THINGS: usize = 200;
/// Roughly how many bytes, so that long lines and many links make shorter lists.
const MAX_BYTES: usize = 200_000;
const MAX_SHAPES: usize = 200;
/// In each direction, of one entity.
const MAX_LINKS: usize = 100;
/// Of the whole map.
const MAX_ALL_LINKS: usize = 100_000;

pub fn commands() -> [Command; 1] {
    [Command::read_only(
        "list-things",
        "Lists what is in a map as data: the line, values, place and size of each shape, model, \
         light, entity and so on, also after it was turned, and which entities start which. Use it to \
         find things by what they are, with filters that combine. Use find-in-map to ask what \
         is at a place or in a direction, and read-map for the lines as they are written.",
        list_things,
    )]
}

/// A map with its text, read afresh.
pub struct Opened {
    /// The name that results use.
    pub file: String,
    pub text: String,
    pub map: Map,
    pub types: EntityTypes,
    pub registry: Registry,
}

impl Opened {
    /// Not refused if nobody could play it, because that is when people ask what is where.
    pub fn new(context: &Context, which: &WhichMap) -> Result<Self, Error> {
        let folder = which.folder.as_deref();
        let (maps, mut registry) = load_parts(context, folder)?;
        let name = which.map.as_deref().unwrap_or_else(|| maps.start());
        let file = folder.map_or(name.into(), |folder| format!("{folder}/{name}"));
        let bytes = maps.read(name).map_err(|error| match folder {
            Some(folder) => error.inside(folder),
            None => error,
        })?;
        let format: Format = registry.take().map_err(Error::failed)?;
        let mut map = (format.parse)(&bytes).map_err(|error| Error::Failed {
            message: error.message,
            file: Some(file.clone()),
            line: error.line,
            fix: error.fix,
        })?;
        // For their size, and what players bump into. `compile-map` says what is missing.
        let assets = maps.assets(registry.take().unwrap_or_default());
        content::place_models(&mut map, &assets, name);
        let (types, _) = maps.entity_types(&mut registry);
        Ok(Self {
            file,
            text: String::from_utf8(bytes).map_err(Error::failed)?,
            map,
            types,
            registry,
        })
    }

    pub fn revision(&self) -> String {
        revision(self.text.as_bytes())
    }

    /// One for each line that says something, in their order.
    pub fn things(&self) -> Vec<Thing<'_>> {
        let map = &self.map;
        let fixed = map.brushes.iter().map(|brush| (brush, None));
        let moving = map.movers.iter().flat_map(|mover| {
            let brushes = mover.brushes.iter();
            brushes.map(|brush| (brush, Some(mover.entity)))
        });
        let mut models: HashMap<usize, Vec<&PlacedModel>> = HashMap::new();
        for model in &map.models {
            if let Some(line) = model.line {
                models.entry(line).or_default().push(model);
            }
        }
        // One line can make several.
        let mut shapes: HashMap<usize, (Vec<&Brush>, Option<usize>)> = HashMap::new();
        for (brush, owner) in fixed.chain(moving) {
            if let Some(line) = brush.line {
                let of_line = shapes.entry(line).or_default();
                of_line.0.push(brush);
                of_line.1 = owner;
            }
        }
        let volumes = map.volumes.iter().filter_map(|v| Some((v.line?, v)));
        let volumes: HashMap<_, _> = volumes.collect();
        let entities = map.entities.iter().enumerate();
        let entities: HashMap<_, _> = entities.filter_map(|(i, e)| Some((e.line?, i))).collect();
        let movers = map.movers.iter().enumerate();
        let movers: HashMap<_, _> = movers.map(|(i, mover)| (mover.entity, i)).collect();

        let lights = map.lights.iter();
        let lights: HashMap<_, _> = lights.filter_map(|l| Some((l.line?, l.entity?))).collect();

        let sprites = map.sprites.iter();
        let sprites = sprites.filter_map(|s| Some((s.line?, (s.bounds(), None))));
        let marks = map.marks.iter().filter_map(|mark| {
            let owner = mark.mover.map(|mover| map.movers[mover].entity);
            Some((mark.line?, (mark.bounds(), owner)))
        });
        let pictures: HashMap<_, _> = sprites.chain(marks).collect();

        let lines = self.text.lines().enumerate();
        let lines = lines.filter_map(|(i, text)| Some((i + 1, text, kind(text)?)));
        let thing = |(line, text, kind)| {
            let (mut brushes, mut owner) = shapes.remove(&line).unwrap_or_default();
            let entity = entities.get(&line).copied();
            let mover = entity.and_then(|entity| movers.get(&entity).copied());
            if let Some(mover) = mover {
                brushes = map.solids_of(mover).collect();
            }
            let models = models.remove(&line).unwrap_or_default();
            if let Some(model) = models.first() {
                brushes = models.iter().flat_map(|model| &model.brushes).collect();
                owner = model.mover.map(|mover| map.movers[mover].entity);
            }
            owner = owner.or_else(|| lights.get(&line).copied());
            let picture = pictures.get(&line).copied();
            owner = owner.or_else(|| picture?.1);
            let volume = volumes.get(&line).copied();
            owner = owner.or_else(|| {
                let volume = volume?;
                let carrier = volume.mover.map(|mover| map.movers[mover].entity);
                carrier.or(volume.switch)
            });
            let around = |a: (Vec3, Vec3), b: (Vec3, Vec3)| (a.0.min(b.0), a.1.max(b.1));
            let bounds = brushes.iter().map(|brush| brush.bounds());
            let bounds = bounds.reduce(around);
            let of_models = models.iter().map(|model| model.bounds());
            let bounds = of_models
                .reduce(around)
                .or_else(|| map.mover_bounds(mover?))
                .or(bounds)
                .or_else(|| picture.map(|(bounds, _)| bounds))
                .or_else(|| volume.map(|volume| (volume.min, volume.max)))
                .or_else(|| bounds_of_lights(map, entity?))
                .or_else(|| place(&map.entities[entity?]))
                .or_else(|| {
                    let at = parse_vector(&read_value(text, "at").filter(|_| entity.is_none())?)?;
                    Some((at, at))
                });
            Thing {
                line,
                text,
                kind,
                entity,
                owner,
                brushes,
                volume,
                models,
                bounds,
            }
        };
        // The first line only names the format.
        lines.skip(1).map(thing).collect()
    }

    pub fn name(&self, entity: usize) -> Option<&str> {
        let mut properties = self.map.entities[entity].properties.iter();
        let (_, name) = properties.find(|(name, _)| name == "name")?;
        Some(name)
    }

    pub fn brief(&self, thing: &Thing) -> Brief {
        let entity = thing.entity.map(|i| &self.map.entities[i]);
        Brief {
            line: thing.line,
            kind: thing.kind.into(),
            type_name: entity.map(|entity| entity.type_name.clone()),
            name: thing.entity.and_then(|i| self.name(i)).map(String::from),
            entity: thing.owner.map(|i| Owner {
                type_name: self.map.entities[i].type_name.clone(),
                name: self.name(i).map(String::from),
                line: self.map.entities[i].line,
            }),
        }
    }
}

/// Of the places of the lights that an entity switches.
pub fn bounds_of_lights(map: &Map, entity: usize) -> Option<(Vec3, Vec3)> {
    let lights = map.lights.iter();
    let places = lights.filter(|light| light.entity == Some(entity));
    let places = places.map(|light| (light.position, light.position));
    places.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// What a line of a map makes.
pub struct Thing<'a> {
    pub line: usize,
    pub text: &'a str,
    /// The first word of the line.
    pub kind: &'a str,
    /// The entity that it is, as an index into `Map::entities`.
    pub entity: Option<usize>,
    /// The entity that the shape, model, mark or light belongs to.
    pub owner: Option<usize>,
    /// One line can make several. For an entity, those of all its shapes. For a model,
    /// what players bump into.
    pub brushes: Vec<&'a Brush>,
    pub volume: Option<&'a Volume>,
    /// Several if the line repeats one along a path.
    pub models: Vec<&'a PlacedModel>,
    /// None for what has no place, such as the sky. Both are the same for a point.
    pub bounds: Option<(Vec3, Vec3)>,
}

#[derive(Deserialize, JsonSchema)]
pub struct WhichMap {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ListThings {
    #[serde(flatten)]
    which: WhichMap,
    /// Only this kind: the first word of a line, such as box, model, light, sprite,
    /// mark, spawn, water or entity, or shape for every solid shape.
    #[serde(default)]
    kind: Option<String>,
    /// Only entities of this type, such as door.
    #[serde(default, rename = "type")]
    type_name: Option<String>,
    /// Only entities with this in their name, in small or capital letters.
    #[serde(default)]
    name: Option<String>,
    /// Only what uses this material, also on a single side.
    #[serde(default)]
    material: Option<String>,
    /// Only these lines.
    #[serde(default)]
    #[schemars(length(min = 1, max = 1000))]
    lines: Option<Vec<usize>>,
    /// Only what is at least partly in this box: two opposite corners, in metres. What
    /// only touches it doesn't count.
    #[serde(default)]
    inside: Option<Space>,
    /// Only the shapes, models, marks, lights and forces of the entity with this name.
    #[serde(default)]
    belongs_to: Option<String>,
    /// Also says what counts for all that the lines don't say.
    #[serde(default)]
    details: bool,
    /// How many to leave out at the start, as next says.
    #[serde(default)]
    skip: usize,
    /// How many to list at most.
    #[serde(default = "all_at_once")]
    #[schemars(range(min = 1, max = 200))]
    limit: usize,
}

fn all_at_once() -> usize {
    MAX_THINGS
}

#[derive(Serialize, JsonSchema)]
struct ThingList {
    /// The map.
    map: String,
    /// Names this version of the map, for the command that changes it.
    revision: String,
    /// How many things there are with these filters.
    count: usize,
    /// They, in the order of their lines. What has nothing to say is left out.
    things: Vec<Listed>,
    /// The skip for the rest, if there are more.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<usize>,
    /// Problems of entities that are not listed here, because only the first 20 of the map
    /// are known.
    #[serde(skip_serializing_if = "is_zero")]
    unknown_problems: usize,
}

fn is_zero(number: &usize) -> bool {
    *number == 0
}

/// Which thing it is.
#[derive(Clone, Serialize, JsonSchema)]
pub struct Brief {
    /// Its line in the map.
    line: usize,
    /// The first word of the line.
    kind: String,
    /// The type of an entity, such as door.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    type_name: Option<String>,
    /// The name of an entity.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The entity that the shape, model, mark, light or force belongs to. All but lights
    /// move with it, and are here where the map puts them. Lights are only switched by it, and
    /// so are water and forces with `switch` alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    entity: Option<Owner>,
}

#[derive(Clone, Serialize, JsonSchema)]
struct Owner {
    /// Its type, such as door.
    #[serde(rename = "type")]
    type_name: String,
    /// Its name.
    name: Option<String>,
    /// Its line in the map.
    line: Option<usize>,
}

#[derive(Serialize, JsonSchema)]
struct Listed {
    #[serde(flatten)]
    brief: Brief,
    /// What the line says, by name and as a map writes it. A name and an owner are above.
    #[serde(skip_serializing_if = "Json::is_empty")]
    values: Json<String, serde_json::Value>,
    /// What single sides have of their own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sides: Vec<Side>,
    /// The corners of a shape that is made from points.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    corners: Vec<[f64; 3]>,
    /// With details: what counts because the line says nothing else.
    #[serde(skip_serializing_if = "Json::is_empty")]
    defaults: Json<String, serde_json::Value>,
    /// With details: what happens without values that depend on something else.
    #[serde(skip_serializing_if = "Json::is_empty")]
    automatic: Json<String, serde_json::Value>,
    /// The lowest and the highest corner of the upright box around it, after it was
    /// turned. Left out for a point, such as a light, or a model whose file is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    bounds: Option<[[f64; 3]; 2]>,
    /// The middle of bounds, or the point.
    #[serde(skip_serializing_if = "Option::is_none")]
    middle: Option<[f64; 3]>,
    /// How large bounds is along x, y and z.
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<[f64; 3]>,
    /// The lines of the shapes, models, marks, lights and forces of an entity, and of the forces and
    /// the water that it switches.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shapes: Vec<usize>,
    /// The entities that this one refers to, such as those it starts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    links_to: Vec<Link>,
    /// The entities that refer to this one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    linked_from: Vec<Link>,
    /// How many shapes and links of it are not listed, because there are too many.
    #[serde(skip_serializing_if = "is_zero")]
    left_out: usize,
    /// What is wrong with the entity.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    problems: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct Side {
    /// Such as +x or slope, as before the shape was turned.
    side: String,
    /// Its material.
    #[serde(skip_serializing_if = "Option::is_none")]
    texture: Option<String>,
    /// How many metres one copy of it covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    tile: Option<String>,
    /// How far it is moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    shift: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Link {
    /// The property that says so, of the entity that refers.
    property: String,
    /// The name of the other entity.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The line of the other entity.
    line: Option<usize>,
}

fn list_things(context: &Context, input: ListThings) -> Result<ThingList, Error> {
    let is_kind = |kind: &str| ["entity", "shape"].contains(&kind) || statement(kind).is_some();
    if let Some(kind) = input.kind.as_deref().filter(|kind| !is_kind(kind)) {
        let known: Vec<_> = statements().iter().map(|known| known.name).collect();
        let known = format!("shape, entity, {}", known.join(", "));
        let kind: String = kind.chars().take(60).collect();
        return Err(wrong("kind", &known, &kind));
    }
    let inside = input.inside.as_ref();
    let inside = inside.map(|space| corners_of("inside", space));
    let inside = inside.transpose()?;
    let opened = Opened::new(context, &input.which)?;
    let mut things = opened.things();
    let lines: Option<HashSet<usize>> = input.lines.map(HashSet::from_iter);
    let name = input.name.map(|name| name.to_lowercase());
    things.retain(|thing| {
        let entity = thing.entity.map(|i| &opened.map.entities[i]);
        let is_of_kind = |kind: &String| match kind.as_str() {
            "shape" => entity.is_none() && thing.models.is_empty() && !thing.brushes.is_empty(),
            kind => thing.kind == kind,
        };
        let has_name = |wanted: &String| {
            let own = thing.entity.and_then(|i| opened.name(i));
            own.is_some_and(|own| own.to_lowercase().contains(wanted))
        };
        let is_of = |name: &String| {
            let owner = thing.owner.and_then(|i| opened.name(i));
            owner == Some(name)
        };
        input.kind.as_ref().is_none_or(is_of_kind)
            && (input.type_name.as_ref())
                .is_none_or(|wanted| entity.is_some_and(|entity| entity.type_name == *wanted))
            && name.as_ref().is_none_or(has_name)
            && lines
                .as_ref()
                .is_none_or(|lines| lines.contains(&thing.line))
            && input.belongs_to.as_ref().is_none_or(is_of)
            && inside.is_none_or(|(min, max)| overlaps(thing, min, max))
            && (input.material.as_ref()).is_none_or(|name| uses(thing, name, &opened))
    });

    let mut lister = Lister::new(&opened, input.details);
    let mut listed = Vec::new();
    let mut bytes = 0;
    for thing in things.iter().skip(input.skip).take(input.limit) {
        let new = lister.listed(thing);
        let count = new.shapes.len() + new.links_to.len() + new.linked_from.len();
        bytes += thing.text.len() + 50 * count;
        if bytes > MAX_BYTES && !listed.is_empty() {
            break;
        }
        listed.push(new);
    }
    let next = input.skip.saturating_add(listed.len());
    Ok(ThingList {
        revision: opened.revision(),
        count: things.len(),
        things: listed,
        next: (next < things.len()).then_some(next),
        unknown_problems: lister.unknown_problems,
        map: opened.file.clone(),
    })
}

/// Whether the line names this material.
fn uses(thing: &Thing, name: &str, opened: &Opened) -> bool {
    // Most lines need no closer look.
    if !thing.text.contains(name) {
        return false;
    }
    let says = |property: &world::Property| {
        property.allows.meaning == Some(Meaning::Material)
            && read_value(thing.text, &property.name).as_deref() == Some(name)
    };
    if let Some(entity) = thing.entity {
        let found = opened.types.get(&opened.map.entities[entity].type_name);
        return found.is_some_and(|found| found.properties().iter().any(says));
    }
    let known = statement(thing.kind);
    known.is_some_and(|known| known.values.iter().any(|value| says(&value.property)))
        || sides(thing.text)
            .iter()
            .any(|side| side.texture.as_deref() == Some(name))
}

/// What the lists of all entities need.
struct Lister<'a> {
    opened: &'a Opened,
    details: bool,
    shapes: HashMap<usize, BTreeSet<usize>>,
    /// By the entity that refers, and by the other one.
    to: BTreeMap<usize, Vec<(usize, &'a str)>>,
    from: BTreeMap<usize, Vec<(usize, &'a str)>>,
    problems: HashMap<usize, Vec<String>>,
    unknown_problems: usize,
}

impl<'a> Lister<'a> {
    fn new(opened: &'a Opened, details: bool) -> Self {
        let map = &opened.map;
        let mut shapes: HashMap<usize, BTreeSet<usize>> = HashMap::new();
        for (i, mover) in map.movers.iter().enumerate() {
            let lines = mover.brushes.iter().map(|brush| brush.line);
            let lines = lines.chain(map.models_of(i).map(|model| model.line));
            let lines = lines.chain(map.marks_of(i).map(|mark| mark.line));
            shapes
                .entry(mover.entity)
                .or_default()
                .extend(lines.flatten());
        }
        let lights = map.lights.iter().map(|light| (light.entity, light.line));
        let owner = |mover: usize| map.movers[mover].entity;
        let forces = map.volumes.iter().map(|v| (v.mover.map(owner), v.line));
        let switched = map.volumes.iter().map(|v| (v.switch, v.line));
        for (entity, line) in lights.chain(forces).chain(switched) {
            if let Some(entity) = entity {
                shapes.entry(entity).or_default().extend(line);
            }
        }
        let (mut to, mut from) = (BTreeMap::new(), BTreeMap::new());
        for (a, b, property) in links(&opened.types, &map.entities, MAX_ALL_LINKS) {
            to.entry(a).or_insert_with(Vec::new).push((b, property));
            from.entry(b).or_insert_with(Vec::new).push((a, property));
        }
        let mut world = World::new(opened.types.clone(), TICK);
        let warnings = game_server::create_entities(&mut world, map);
        let unknown_problems = warnings.total - warnings.first.len();
        let mut problems: HashMap<_, Vec<_>> = HashMap::new();
        for warning in warnings.first {
            let of_entity = problems.entry(warning.entity).or_default();
            of_entity.push(warning.error.to_string());
        }
        Self {
            opened,
            details,
            shapes,
            to,
            from,
            problems,
            unknown_problems,
        }
    }

    fn listed(&mut self, thing: &Thing) -> Listed {
        let size = |(min, max): (Vec3, Vec3)| (min != max).then_some(max - min);
        let known = statement(thing.kind);
        let is_from_points =
            known.is_some_and(|k| k.repeats.iter().any(|repeat| repeat.name == "at"));
        let mut corners: Vec<[f64; 3]> = Vec::new();
        if is_from_points {
            let faces = thing.brushes.iter().flat_map(|brush| brush.faces());
            for corner in faces.flat_map(|face| face.corners()) {
                let corner = rounded(*corner);
                if !corners.contains(&corner) {
                    corners.push(corner);
                }
            }
        }
        let sides = sides(thing.text).into_iter().map(|side| Side {
            side: side.name,
            texture: side.texture,
            tile: side.tile,
            shift: side.shift,
        });
        let empty = BTreeSet::new();
        let shapes = thing.entity.and_then(|entity| self.shapes.get(&entity));
        let shapes = shapes.unwrap_or(&empty);
        let mut left_out = shapes.len().saturating_sub(MAX_SHAPES);
        let mut links = |of: &BTreeMap<usize, Vec<(usize, &str)>>| -> Vec<Link> {
            let links = thing.entity.and_then(|entity| of.get(&entity));
            let links = links.map_or(&[][..], Vec::as_slice);
            left_out += links.len().saturating_sub(MAX_LINKS);
            let link = |&(other, property): &(usize, &str)| Link {
                property: property.into(),
                name: self.opened.name(other).map(String::from),
                line: self.opened.map.entities[other].line,
            };
            links.iter().take(MAX_LINKS).map(link).collect()
        };
        let (links_to, linked_from) = (links(&self.to), links(&self.from));
        let mut listed = Listed {
            brief: self.opened.brief(thing),
            values: Json::new(),
            sides: sides.collect(),
            corners,
            defaults: Json::new(),
            automatic: Json::new(),
            bounds: (thing.bounds.filter(|bounds| size(*bounds).is_some()))
                .map(|(min, max)| [min, max].map(rounded)),
            middle: thing.bounds.map(|(min, max)| rounded((min + max) / 2.0)),
            size: thing.bounds.and_then(size).map(rounded),
            shapes: shapes.iter().copied().take(MAX_SHAPES).collect(),
            links_to,
            linked_from,
            left_out,
            problems: (thing.entity)
                .and_then(|entity| self.problems.remove(&entity))
                .unwrap_or_default(),
        };
        self.add_values(thing, &mut listed);
        listed
    }

    fn add_values(&self, thing: &Thing, listed: &mut Listed) {
        let Listed {
            values,
            defaults,
            automatic,
            ..
        } = listed;
        if let Some(entity) = thing.entity.map(|i| &self.opened.map.entities[i]) {
            for (name, value) in entity.properties.iter().filter(|(name, _)| name != "name") {
                values.insert(name.clone(), value.clone().into());
            }
            let known = self.opened.types.get(&entity.type_name);
            let known = known.filter(|_| self.details).into_iter();
            for property in known.flat_map(|known| known.properties()) {
                if property.role != Role::State && !values.contains_key(&property.name) {
                    let default = property.default.written();
                    defaults.insert(property.name.clone(), default.into());
                }
            }
            return;
        }
        let known = statement(thing.kind).into_iter();
        for setting in known.flat_map(|known| &known.values) {
            let property = &setting.property;
            let name = property.name.clone();
            if let Some(value) = read_value(thing.text, &name) {
                if name != "entity" {
                    values.insert(name, value.into());
                }
            } else if let Some(what) = setting.automatic.filter(|_| self.details) {
                automatic.insert(name, what.into());
            } else if self.details {
                defaults.insert(name, property.default.written().into());
            }
        }
    }
}
