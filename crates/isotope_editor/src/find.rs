// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is where in a map, and the command that says it.
//!
//! It looks at every shape once. A map can't have more than some thousands, so a
//! `box_tree` would take longer to build than it saves.

use crate::command_line::wrong;
use crate::maps::rounded;
use crate::things::{Brief, MAX_THINGS, Opened, Thing, WhichMap};
use commands::{Command, Context, Error};
use glam::{DVec3, Vec3};
use map_api::{Brush, Face, MAX_COORDINATE, Map, PlacedModel, VolumeKind};
use physics_api::{Backend, BadStart, PLAYER_WIDTH, STANDING_HEIGHT};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Closer than this is at the same place, in metres.
const NEAR: f64 = 1e-4;
/// Between two parts of one shape, such as an arch, there is no gap.
const GAP: f64 = 1e-3;
const MAX_NEAREST: usize = 10;
/// Longer than any line through a map.
const FAR: f64 = 4.0 * MAX_COORDINATE as f64;

/// Two opposite corners.
pub type Space = [[f32; 3]; 2];

pub fn commands() -> [Command; 1] {
    [Command::read_only(
        "find-in-map",
        "Says what is where in a map, with exact numbers. Give one of three: at, a point, for \
         what is there, the floor below, the room around it and whether a player can stand \
         there, before you put something there; from with toward or direction, for what a \
         straight line meets, such as whether a lamp can be seen or how thick a wall is; or \
         box, for what is in a space. Shapes of entities count where the map puts them. Use \
         list-things for the values of what it finds, or to find things by kind, name or \
         material.",
        find_in_map,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct FindInMap {
    #[serde(flatten)]
    which: WhichMap,
    /// A point: x, y and z in metres. To put something on a floor, give a point above it.
    #[serde(default)]
    at: Option<[f32; 3]>,
    /// Where a line starts. It needs toward or direction.
    #[serde(default)]
    from: Option<[f32; 3]>,
    /// The point where the line ends.
    #[serde(default)]
    toward: Option<[f32; 3]>,
    /// The way that the line goes, through the whole map, such as 0 0 -1 for down. Its
    /// length doesn't matter.
    #[serde(default)]
    direction: Option<[f32; 3]>,
    /// Two opposite corners of an upright box. What only touches it doesn't count.
    #[serde(default, rename = "box")]
    space: Option<Space>,
}

#[derive(Serialize, JsonSchema)]
struct Answer {
    /// The map.
    map: String,
    /// Names this version of the map, for the command that changes it.
    revision: String,
    /// For at.
    #[serde(flatten)]
    around: Option<Around>,
    /// For from: what the line meets, in this order. It goes on behind solid things. What
    /// it starts in is left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    hits: Option<Vec<Hit>>,
    /// For box: what is at least partly in it, in the order of the lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    things: Option<Vec<Brief>>,
    /// How many more things there are, because only 200 are listed.
    #[serde(skip_serializing_if = "Option::is_none")]
    left_out: Option<usize>,
}

/// What is around a point.
#[derive(Serialize, JsonSchema)]
struct Around {
    /// What the point is in. Nothing is in a surface.
    contains: Vec<Brief>,
    /// The nearest solid thing below. Left out if there is none, or if the point is in
    /// something solid.
    #[serde(skip_serializing_if = "Option::is_none")]
    below: Option<Hit>,
    /// The nearest solid thing above.
    #[serde(skip_serializing_if = "Option::is_none")]
    above: Option<Hit>,
    /// How far one can go from here until something solid. Left out if the point is in
    /// something solid.
    #[serde(skip_serializing_if = "Option::is_none")]
    room: Option<Room>,
    /// Whether a standing player has room with the feet here, as at a spawn.
    standing: Standing,
    /// The 10 nearest things that the point is not in, the nearest first. Things
    /// without a place, such as the sky, don't count.
    nearest: Vec<Near>,
}

/// In metres, along a line without any width. Nothing for a direction without an end.
#[derive(Serialize, JsonSchema)]
struct Room {
    /// East.
    #[serde(rename = "+x")]
    east: Option<f64>,
    /// West.
    #[serde(rename = "-x")]
    west: Option<f64>,
    /// North.
    #[serde(rename = "+y")]
    north: Option<f64>,
    /// South.
    #[serde(rename = "-y")]
    south: Option<f64>,
    /// Up.
    #[serde(rename = "+z")]
    up: Option<f64>,
    /// Down.
    #[serde(rename = "-z")]
    down: Option<f64>,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum Standing {
    /// There is room, and a floor somewhere below.
    Fits,
    /// Something solid is in the way.
    Blocked,
    /// There is room, but the player would fall out of the map.
    NoFloor,
}

#[derive(Serialize, JsonSchema)]
struct Near {
    #[serde(flatten)]
    thing: Brief,
    /// How far its nearest point is, in metres.
    distance: f64,
}

#[derive(Serialize, JsonSchema)]
struct Hit {
    #[serde(flatten)]
    thing: Brief,
    /// Where the line gets into it.
    point: [f64; 3],
    /// How far that is from the start, in metres.
    distance: f64,
    /// Where the line leaves it, as a distance from the start.
    until: f64,
    /// The side of the thing there, such as +x, as before it was turned.
    #[serde(skip_serializing_if = "Option::is_none")]
    side: Option<String>,
    /// The material there.
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<String>,
    /// Whether it stops players. Water, ladders, forces, the areas of entities and models with
    /// solid none don't.
    is_solid: bool,
    /// Whether it is a shape that the map calls `unseen`: it stops players, but is not drawn.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    is_unseen: bool,
}

fn find_in_map(context: &Context, input: FindInMap) -> Result<Answer, Error> {
    let given = [
        input.at.is_some(),
        input.from.is_some(),
        input.space.is_some(),
    ];
    if given.iter().filter(|is_given| **is_given).count() != 1 {
        let found = "none or several of them";
        return Err(wrong("input", "exactly one of at, from and box", found));
    }
    if input.from.is_none() && (input.toward.is_some() || input.direction.is_some()) {
        let expected = "toward and direction only together with from";
        return Err(wrong("input", expected, "one of them without it"));
    }
    let at = input.at.map(|at| point("at", at)).transpose()?;
    let line = input.from.map(|from| Line::new(from, &input)).transpose()?;
    let space = input.space.as_ref();
    let space = space.map(|space| corners_of("box", space)).transpose()?;

    let mut opened = Opened::new(context, &input.which)?;
    let physics: Backend = opened.registry.take().map_err(Error::failed)?;
    let mut things = opened.things();
    // Their shapes and models are there too.
    let movers = opened.map.movers.iter();
    let have_shapes: HashSet<usize> = movers.map(|mover| mover.entity).collect();
    things.retain(|thing| thing.entity.is_none_or(|i| !have_shapes.contains(&i)));
    let mut answer = Answer {
        map: opened.file.clone(),
        revision: opened.revision(),
        around: at.map(|at| around(&opened, &things, physics, at)),
        hits: None,
        things: None,
        left_out: None,
    };
    let mut count = 0;
    if let Some(line) = line {
        let hits = line.hits(&opened, &things);
        count = hits.len();
        answer.hits = Some(hits.into_iter().take(MAX_THINGS).collect());
    }
    if let Some((min, max)) = space {
        things.retain(|thing| overlaps(thing, min, max));
        count = things.len();
        let first = things.iter().take(MAX_THINGS);
        answer.things = Some(first.map(|thing| opened.brief(thing)).collect());
    }
    answer.left_out = count.checked_sub(MAX_THINGS).filter(|more| *more > 0);
    Ok(answer)
}

/// Refuses what no map can have.
fn point(field: &str, point: [f32; 3]) -> Result<Vec3, Error> {
    let found = Vec3::from(point);
    // Not the other way round, so that what is not a number is refused.
    match found.abs().cmple(Vec3::splat(MAX_COORDINATE)).all() {
        true => Ok(found),
        false => Err(wrong(
            field,
            "numbers from -1000 to 1000, because no map is larger",
            &format!("{point:?}"),
        )),
    }
}

/// The lowest and the highest corner of a box that someone gave.
pub fn corners_of(field: &str, [a, b]: &Space) -> Result<(Vec3, Vec3), Error> {
    let (a, b) = (point(field, *a)?, point(field, *b)?);
    Ok((a.min(b), a.max(b)))
}

fn around(opened: &Opened, things: &[Thing], physics: Backend, at: Vec3) -> Around {
    let from = at.as_dvec3();
    let contains = |thing: &&Thing| contains(thing, from);
    let inside: Vec<&Thing> = things.iter().filter(contains).collect();
    let is_in_solid = inside.iter().any(|thing| is_solid(thing));
    let first = |way: DVec3| {
        let line = Line {
            from,
            way,
            end: FAR,
        };
        let solid = things.iter().filter(|thing| is_solid(thing));
        let hits = solid.flat_map(|thing| line.through(thing));
        let hit = hits.min_by(|a, b| a.enter.total_cmp(&b.enter));
        hit.map(|hit| line.hit(opened, hit))
    };
    let first = |way| (!is_in_solid).then(|| first(way)).flatten();
    let (below, above) = (first(DVec3::NEG_Z), first(DVec3::Z));
    let until = |hit: Option<&Hit>| hit.map(|hit| hit.distance);
    let room = (!is_in_solid).then(|| Room {
        east: until(first(DVec3::X).as_ref()),
        west: until(first(DVec3::NEG_X).as_ref()),
        north: until(first(DVec3::Y).as_ref()),
        south: until(first(DVec3::NEG_Y).as_ref()),
        up: until(above.as_ref()),
        down: until(below.as_ref()),
    });
    let mut nearest = Vec::new();
    // Nothing is nearer than the box around it, so most things need no closer look.
    let others = things.iter().filter(|thing| !self::contains(thing, from));
    let others = others.filter_map(|thing| Some((to_box(thing.bounds?, from), thing)));
    let mut others: Vec<_> = others.collect();
    others.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (at_least, thing) in others {
        if nearest.len() == MAX_NEAREST && nearest.last().is_some_and(|(d, _)| *d <= at_least) {
            break;
        }
        let shapes = thing.brushes.iter().map(|brush| to_shape(brush, from));
        let distance = shapes.reduce(f64::min).unwrap_or(at_least);
        let i = nearest.partition_point(|(other, _)| *other <= distance);
        nearest.insert(i, (distance, thing));
        nearest.truncate(MAX_NEAREST);
    }
    let near = |(distance, thing)| Near {
        thing: opened.brief(thing),
        distance: thousandths(distance),
    };
    Around {
        contains: (inside.iter().take(MAX_THINGS))
            .map(|thing| opened.brief(thing))
            .collect(),
        below,
        above,
        room,
        standing: standing(things, physics, at),
        nearest: nearest.into_iter().map(near).collect(),
    }
}

/// Asks the physics, as for a player start.
fn standing(things: &[Thing], physics: Backend, at: Vec3) -> Standing {
    // Only what a player can meet who falls from here, because the physics needs a while
    // for a whole map.
    let half = Vec3::new(PLAYER_WIDTH, PLAYER_WIDTH, 0.0);
    let (min, max) = (at - half, at + half + Vec3::Z * 2.0 * STANDING_HEIGHT);
    let brushes = things.iter().flat_map(|thing| &thing.brushes);
    let near = brushes.filter(|brush| {
        let (low, high) = brush.bounds();
        low.cmple(max).all() && high.truncate().cmpge(min.truncate()).all()
    });
    let map = Map {
        brushes: near.map(|brush| Brush::clone(brush)).collect(),
        ..Map::default()
    };
    match (physics.create)(&map).check_start(at) {
        Ok(()) => Standing::Fits,
        Err(BadStart::Blocked) => Standing::Blocked,
        Err(BadStart::NoFloor) => Standing::NoFloor,
    }
}

fn is_solid(thing: &Thing) -> bool {
    !thing.brushes.is_empty()
}

struct Line {
    from: DVec3,
    /// 1 long.
    way: DVec3,
    /// How long it is.
    end: f64,
}

/// Where a line is in a thing, in metres from its start.
struct Part<'a> {
    thing: &'a Thing<'a>,
    enter: f64,
    leave: f64,
    side: SideThere<'a>,
}

#[derive(Clone, Copy)]
enum SideThere<'a> {
    Face(&'a Face),
    /// Of a box that is no shape.
    Normal(DVec3),
}

impl Line {
    fn new(from: [f32; 3], input: &FindInMap) -> Result<Self, Error> {
        let from = point("from", from)?.as_dvec3();
        let (field, by, end) = match (input.toward, input.direction) {
            (Some(toward), None) => {
                let by = point("toward", toward)?.as_dvec3() - from;
                ("toward", by, by.length())
            }
            (None, Some(direction)) => ("direction", Vec3::from(direction).as_dvec3(), FAR),
            _ => {
                let found = "none or both of them";
                return Err(wrong(
                    "input",
                    "from with either toward or direction",
                    found,
                ));
            }
        };
        let way = by.try_normalize().ok_or_else(|| {
            let expected = "somewhere else than from, or a way that is not 0 0 0";
            wrong(field, expected, "no way to go")
        })?;
        Ok(Self { from, way, end })
    }

    fn hits(&self, opened: &Opened, things: &[Thing]) -> Vec<Hit> {
        let mut parts: Vec<Part> = things
            .iter()
            .flat_map(|thing| match thing.models[..] {
                [] => self.through(thing).collect::<Vec<_>>(),
                ref models => (models.iter())
                    .filter_map(|model| self.seen(thing, model))
                    .collect(),
            })
            .collect();
        parts.sort_by(|a, b| a.enter.total_cmp(&b.enter));
        parts
            .into_iter()
            .map(|part| self.hit(opened, part))
            .collect()
    }

    /// From the first to the last surface of a model that people see. A click in the
    /// window hits the same.
    fn seen<'a>(&self, thing: &'a Thing<'a>, model: &PlacedModel) -> Option<Part<'a>> {
        let (min, max) = thing.bounds?;
        let point = |along: f64| (self.from + self.way * along).as_vec3();
        let (share, normal) = model.hit(self.from.as_vec3(), (self.way * FAR).as_vec3())?;
        let enter = f64::from(share) * FAR;
        // Nothing of it is further away than that, so the way back finds the end.
        let far = f64::from(min.distance(max)) + 1.0;
        let back = model.hit(point(enter + far), (self.way * -far).as_vec3());
        let leave = enter + far - back.map_or(far, |(share, _)| f64::from(share) * far);
        let side = SideThere::Normal(normal.as_dvec3());
        (enter <= self.end + NEAR).then_some(Part {
            thing,
            enter,
            leave,
            side,
        })
    }

    /// Each time that it gets into the thing on its way. Not where it starts.
    fn through<'a>(&self, thing: &'a Thing<'a>) -> impl Iterator<Item = Part<'a>> {
        let parts = self.parts(thing).into_iter();
        parts
            .filter(|part| part.enter > -NEAR && part.leave > NEAR && part.enter <= self.end + NEAR)
    }

    /// All parts of the endless line through its start that are in the thing.
    fn parts<'a>(&self, thing: &'a Thing<'a>) -> Vec<Part<'a>> {
        let part = |(enter, leave, side)| Part {
            thing,
            enter,
            leave,
            side,
        };
        let Some((min, max)) = thing.bounds.filter(|(min, max)| min != max) else {
            return Vec::new();
        };
        if !is_solid(thing) {
            let sides = DVec3::AXES.into_iter().flat_map(|axis| {
                let (low, high) = (axis.dot(min.as_dvec3()), axis.dot(max.as_dvec3()));
                [(axis, high), (-axis, -low)].map(|side| (side, SideThere::Normal(side.0)))
            });
            return self.within(sides).map(part).into_iter().collect();
        }
        let shapes = thing.brushes.iter().filter_map(|brush| {
            let faces = brush.faces().iter().map(|face| {
                let plane = &face.plane;
                let plane = (plane.normal.as_dvec3(), f64::from(plane.distance));
                (plane, SideThere::Face(face))
            });
            self.within(faces).map(part)
        });
        let mut shapes: Vec<Part> = shapes.collect();
        shapes.sort_by(|a, b| a.enter.total_cmp(&b.enter));
        let mut parts: Vec<Part> = Vec::new();
        for next in shapes {
            match parts.last_mut() {
                Some(last) if next.enter <= last.leave + GAP => {
                    last.leave = last.leave.max(next.leave);
                }
                _ => parts.push(next),
            }
        }
        parts
    }

    /// Where the endless line gets in and out of what is behind all these planes.
    fn within<'a>(
        &self,
        sides: impl Iterator<Item = ((DVec3, f64), SideThere<'a>)>,
    ) -> Option<(f64, f64, SideThere<'a>)> {
        let (mut enter, mut leave, mut there) = (f64::MIN, f64::MAX, None);
        for ((normal, distance), side) in sides {
            let outside = normal.dot(self.from) - distance;
            let speed = normal.dot(self.way);
            if speed.abs() < 1e-6 {
                // A line along a surface is in what begins there, such as the wall on a
                // floor, and not in what ends there, such as the floor.
                let begins = normal.to_array().into_iter().rev();
                let begins = begins.into_iter().find(|n| n.abs() > 1e-6);
                let allowed = if begins < Some(0.0) { NEAR } else { -NEAR };
                if outside > allowed {
                    return None;
                }
            } else if speed > 0.0 {
                leave = leave.min(outside / -speed);
            } else if outside / -speed > enter {
                (enter, there) = (outside / -speed, Some(side));
            }
        }
        there
            .filter(|_| leave > enter + NEAR)
            .map(|side| (enter, leave, side))
    }

    fn hit(&self, opened: &Opened, part: Part) -> Hit {
        let (side, texture) = match part.side {
            // A model has no sides that a map can name.
            _ if !part.thing.models.is_empty() => (None, None),
            SideThere::Face(face) => (face.side.as_deref().map(String::from), Some(face.paint)),
            SideThere::Normal(normal) => {
                let axis = (0..3).find(|i| normal[*i] != 0.0).unwrap_or(0);
                let sign = if normal[axis] > 0.0 { '+' } else { '-' };
                let surface = part.thing.volume.and_then(|volume| match volume.kind {
                    VolumeKind::Water { paint, .. } => Some(paint),
                    VolumeKind::Ladder { .. } | VolumeKind::Force(_) => None,
                });
                let surface = surface.filter(|_| normal.z > 0.0);
                (Some(format!("{sign}{}", ["x", "y", "z"][axis])), surface)
            }
        };
        let enter = part.enter.max(0.0);
        let texture = texture.and_then(|paint| opened.map.textures.get(paint.texture));
        Hit {
            thing: opened.brief(part.thing),
            point: rounded((self.from + self.way * enter).as_vec3()),
            distance: thousandths(enter),
            until: thousandths(part.leave),
            side,
            material: texture.cloned(),
            is_solid: is_solid(part.thing),
            is_unseen: part.thing.brushes.iter().any(|brush| brush.unseen),
        }
    }
}

fn thousandths(n: f64) -> f64 {
    (n * 1000.0).round() / 1000.0
}

/// Whether a point is in it. Those on the surface of a shape are not, but those at the
/// edge of water or an area are, because feet on the floor count there.
fn contains(thing: &Thing, at: DVec3) -> bool {
    let Some((min, max)) = thing.bounds.filter(|(min, max)| min != max) else {
        return false;
    };
    if to_box((min, max), at) > NEAR {
        return false;
    }
    if !is_solid(thing) {
        return true;
    }
    // Between two parts of an arch, it is in neither, but still in the arch.
    DVec3::AXES.iter().all(|way| {
        let (way, end) = (*way, FAR);
        let line = Line { from: at, way, end };
        let parts = line.parts(thing);
        parts
            .iter()
            .any(|part| part.enter < -NEAR && part.leave > NEAR)
    })
}

/// How far a point is from a box, and 0 inside.
fn to_box((min, max): (Vec3, Vec3), at: DVec3) -> f64 {
    at.distance(at.clamp(min.as_dvec3(), max.as_dvec3()))
}

/// How far a point outside is from a shape.
fn to_shape(brush: &Brush, at: DVec3) -> f64 {
    let to_face = |face: &Face| {
        let normal = face.plane.normal.as_dvec3();
        let height = normal.dot(at) - f64::from(face.plane.distance);
        let corners = face.corners().iter().map(|corner| corner.as_dvec3());
        let edges = corners.clone().zip(corners.cycle().skip(1));
        if edges
            .clone()
            .all(|(a, b)| normal.cross(b - a).dot(at - a) >= 0.0)
        {
            return height.abs();
        }
        let to_edge = edges.map(|(a, b)| {
            let along = b - a;
            let share = (at - a).dot(along) / along.length_squared();
            at.distance(a + along * share.clamp(0.0, 1.0))
        });
        to_edge.fold(f64::INFINITY, f64::min)
    };
    let distances = brush.faces().iter().map(to_face);
    distances.fold(f64::INFINITY, f64::min)
}

/// Whether a thing is at least partly in a box. Touching it is not enough, except for
/// what has no size.
pub fn overlaps(thing: &Thing, min: Vec3, max: Vec3) -> bool {
    let Some((low, high)) = thing.bounds else {
        return false;
    };
    let (min, max) = (min.as_dvec3(), max.as_dvec3());
    let (low, high) = (low.as_dvec3(), high.as_dvec3());
    let is_beside = |i: usize| {
        let shared = high[i].min(max[i]) - low[i].max(min[i]);
        let is_flat = high[i] == low[i] || max[i] == min[i];
        if is_flat {
            shared < 0.0
        } else {
            shared <= NEAR
        }
    };
    if (0..3).any(is_beside) {
        return false;
    }
    !is_solid(thing)
        || thing
            .brushes
            .iter()
            .any(|brush| is_partly_in(brush, min, max))
}

fn is_partly_in(brush: &Brush, min: DVec3, max: DVec3) -> bool {
    // Either a face reaches into the box, or the box is all inside.
    let edge = DVec3::splat(NEAR).min((max - min) / 2.0);
    let (min, max) = (min + edge, max - edge);
    let is_in = |face: &Face| {
        let corners = face.corners().iter().map(|corner| corner.as_dvec3());
        let mut corners: Vec<DVec3> = corners.collect();
        for i in 0..3 {
            corners = cut(&corners, i, min[i], 1.0);
            corners = cut(&corners, i, max[i], -1.0);
        }
        !corners.is_empty()
    };
    brush.faces().iter().any(is_in) || brush.contains(((min + max) / 2.0).as_vec3())
}

/// The part of a polygon on one side of `limit`.
fn cut(corners: &[DVec3], axis: usize, limit: f64, sign: f64) -> Vec<DVec3> {
    let is_in = |p: &DVec3| (p[axis] - limit) * sign >= 0.0;
    let mut kept = Vec::with_capacity(corners.len() + 1);
    for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        if is_in(a) {
            kept.push(*a);
        }
        if is_in(a) != is_in(b) {
            let mut between = a.lerp(*b, (limit - a[axis]) / (b[axis] - a[axis]));
            between[axis] = limit;
            kept.push(between);
        }
    }
    kept
}
