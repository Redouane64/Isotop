// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Moves, turns and scales any things of a map. The window and commands both use this, so
//! both give the same map.

use crate::aim::brushes;
use crate::group::{bounds, parts};
use crate::line::{Edit, Name, ShapeLine, number};
use crate::solid::{self, Solid, few_digits, tidy_near};
use crate::turn::within_a_circle;
use crate::volume::is_volume;
use glam::{BVec3, DMat3, DVec3, Vec3};
use map_api::{
    Entity, MAX_COORDINATE, MAX_PICTURE, MAX_SCALE, MIN_PICTURE, MIN_SCALE, MIN_WATER, Map, Mark,
    PlacedModel,
};
use std::collections::{BTreeMap, BTreeSet};
use world::{EntityType, EntityTypes, Meaning, Property, Role, Value};

/// Nothing gets thinner than this, in metres. What is thinner already can stay so.
const THIN: f64 = 0.01;
/// Differences below this come from rounding.
const NEAR: f64 = 1e-6;

const OUTSIDE: &str = "would reach further than 1000 m from the middle of the map";
const TOO_THIN: &str = "would get thinner than 1 cm";
const NO_NUMBERS: &str = "has a number that can't be read";
const QUARTERS: &str = "can only turn around Z, by 90, 180 or 270 degrees";
const TURNED: &str = "is turned, so it can't be scaled along only one axis of the map. Scale it alone \
     along its own axes, or all three axes alike";
const EVENLY: &str = "is a model, so it can only be scaled along all three axes alike";
const SQUARE: &str = "is square, so it can only be scaled along all three axes alike";
const FACES_US: &str = "always faces the camera, so it can only be scaled along X and Y alike";
const BENDS: &str = "has round bends, so it can only be scaled along all three axes alike";
const LEVEL: &str = "follows a path and never leans to a side, so it can only turn around Z";
const NO_SIZE: &str = "follows a path, so only its line can give it another size, or a larger path";
const IDLE: &str = "has nothing that this changes";
const UPRIGHT: &str = "can only turn around Z, because it faces a direction seen from above";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// In metres.
    Move(Vec3),
    /// Counter-clockwise, seen from where the axis points to.
    Rotate { axis: Vec3, degrees: f64 },
    /// The same, and then a move in metres.
    Place { axis: Vec3, degrees: f64, by: Vec3 },
    /// How many times as large along each of the axes.
    Scale { by: Vec3, axes: Axes },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axes {
    World,
    /// Those of a single shape or model that is turned. Everything else has those of the world.
    Own,
}

/// What can be done with some things, so that people see only the handles that work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allowed {
    pub moves: bool,
    /// Around each axis.
    pub turns: [bool; 3],
    /// Whether they turn only by 90, 180 or 270 degrees.
    pub only_quarters: bool,
    /// Along each axis alone.
    pub scales: [bool; 3],
    /// Along all three alike.
    pub grows: bool,
}

/// What each of these lines says after the change, by its line. Lines that stay the same
/// are left out. The line of an entity brings its shapes with it. An error says which
/// thing can't be changed so, and why.
pub fn changed(
    lines: &BTreeSet<usize>,
    (map, text): (&Map, &str),
    types: &EntityTypes,
    change: &Change,
    around: Vec3,
) -> Result<BTreeMap<usize, String>, String> {
    let things = things(lines, (map, text), types)?;
    let step = Step::new(change, around, axes(lines, text, Axes::Own))?;
    let mut new = BTreeMap::new();
    if step.is_nothing() {
        return Ok(new);
    }
    for (line, thing) in &things {
        let changed = match thing.refusal(&step) {
            Some(why) => Err(why),
            None => thing.changed(&step, (map, *line), things.len() == 1),
        };
        let changed = changed.map_err(|why| thing.says(*line, why))?;
        if changed != thing.shape.text {
            new.insert(*line, changed);
        }
    }
    // A shape that is turned can reach further than the numbers in its line.
    for brush in brushes(map) {
        let Some((line, thing)) = brush.line.and_then(|line| things.get_key_value(&line)) else {
            continue;
        };
        let mut corners = brush.faces().iter().flat_map(|face| face.corners());
        if corners.any(|p| is_outside(step.place(p.as_dvec3()))) {
            return Err(thing.says(*line, OUTSIDE));
        }
    }
    for model in &map.models {
        let Some((line, thing)) = model.line.and_then(|line| things.get_key_value(&line)) else {
            continue;
        };
        if corners_of(model).any(|p| is_outside(step.place(p.as_dvec3()))) {
            return Err(thing.says(*line, OUTSIDE));
        }
    }
    match only(&things) {
        Some((line, thing)) if new.is_empty() && thing.is_idle(&step) => {
            Err(thing.says(*line, IDLE))
        }
        _ => Ok(new),
    }
}

/// The corners of the box around a model, which turns with it. None while nobody has
/// loaded its file: then only its place counts.
fn corners_of(model: &PlacedModel) -> impl Iterator<Item = Vec3> {
    let place = model.transform();
    let corners = |i| BVec3::new(i & 1 != 0, i & 2 != 0, i & 4 != 0);
    let shape = model.shape.iter();
    shape.flat_map(move |shape| {
        let corners = (0..8).map(move |i| Vec3::select(corners(i), shape.max, shape.min));
        corners.map(move |p| place.transform_point3(p))
    })
}

/// The middle of all of them, around which people turn and scale. That of a single shape
/// stays where it is however the shape turns. A single model, sprite or mark turns and scales around its
/// own origin instead, which its line says: such as the foot of a lamp, which then stays on
/// the floor.
pub fn middle((map, text): (&Map, &str), lines: &BTreeSet<usize>) -> Option<Vec3> {
    let lines = with_shapes(map, lines);
    let own = single(&lines, text).and_then(ShapeLine::new);
    let has_origin = |shape: &&ShapeLine| ["model", "sprite", "mark"].contains(&shape.kind);
    if let Some(placed) = own.as_ref().filter(has_origin) {
        return Some(placed.at()?.as_vec3());
    }
    if let Some((min, max)) = own.and_then(|shape| shape.corners()) {
        return Some(((min + max) / 2.0).as_vec3());
    }
    let (min, max) = bounds(map, &lines)?;
    Some((min + max) / 2.0)
}

/// Which changes these things can have along `axes`, and around them.
pub fn allowed(
    lines: &BTreeSet<usize>,
    (map, text): (&Map, &str),
    types: &EntityTypes,
    axes: Axes,
) -> Allowed {
    let Ok(things) = things(lines, (map, text), types) else {
        return Allowed::default();
    };
    let ways = self::axes(lines, text, axes);
    let can = |change: Change| {
        Step::new(&change, Vec3::ZERO, ways).is_ok_and(|step| {
            let is_idle = only(&things).is_some_and(|(_, thing)| thing.is_idle(&step));
            !things.is_empty()
                && !is_idle
                && things.values().all(|thing| thing.refusal(&step).is_none())
        })
    };
    let turn = |i: usize, degrees| {
        let axis = ways[i];
        can(Change::Rotate { axis, degrees })
    };
    // Any other size and angle would do.
    let scale = |by| can(Change::Scale { by, axes });
    let turns = [0, 1, 2].map(|i| turn(i, 90.0));
    Allowed {
        moves: can(Change::Move(Vec3::ONE)),
        turns,
        only_quarters: (0..3).any(|i| turns[i] && !turn(i, 45.0)),
        scales: Vec3::AXES.map(|axis| scale(Vec3::ONE + axis)),
        grows: scale(Vec3::splat(2.0)),
    }
}

/// The directions that `Axes` stands for, each 1 long.
pub fn axes(lines: &BTreeSet<usize>, text: &str, axes: Axes) -> [Vec3; 3] {
    let shape = single(lines, text)
        .filter(|_| axes == Axes::Own)
        .and_then(ShapeLine::new);
    let turned = shape.filter(|shape| shape.kind == "model" || shape.corners().is_some());
    let rotation = turned.and_then(|shape| Some(rotation(angles(&shape)?)));
    rotation.map_or(Vec3::AXES, |r| {
        [r.x_axis, r.y_axis, r.z_axis].map(|axis| axis.as_vec3())
    })
}

/// The text of the only line, if there is only one.
pub fn single<'a>(lines: &BTreeSet<usize>, text: &'a str) -> Option<&'a str> {
    let line = lines.first().filter(|_| lines.len() == 1)?;
    text.lines().nth(line.checked_sub(1)?)
}

fn only<'a, 'b>(things: &'b BTreeMap<usize, Thing<'a>>) -> Option<(&'b usize, &'b Thing<'a>)> {
    things.first_key_value().filter(|_| things.len() == 1)
}

/// These lines and those of the shapes, models, marks and lights of their entities.
pub fn with_shapes(map: &Map, lines: &BTreeSet<usize>) -> BTreeSet<usize> {
    let mut all = lines.clone();
    for (line, entity) in parts(map) {
        if entity.line.is_some_and(|line| lines.contains(&line)) {
            all.extend(line);
        }
    }
    all
}

/// A change as what it does to every point.
struct Step {
    linear: DMat3,
    around: DVec3,
    shift: DVec3,
    how: How,
}

enum How {
    Move,
    /// Around Z, in degrees to the left, seen from above. Also as a number of turns by
    /// 90 degrees to the left, if it is one.
    Turn(f64, Option<usize>),
    /// Around any other axis.
    Tilt,
    /// How many times as large it gets, if that is the same along all axes.
    Scale(Option<f64>),
}

impl Step {
    fn new(change: &Change, around: Vec3, own: [Vec3; 3]) -> Result<Self, &'static str> {
        const NOT_FINITE: &str = "Give numbers that are finite.";
        if !around.is_finite() {
            return Err(NOT_FINITE);
        }
        let mut step = Self {
            linear: DMat3::IDENTITY,
            around: tidy_near(around),
            shift: DVec3::ZERO,
            how: How::Move,
        };
        match *change {
            Change::Move(by) if by.is_finite() => step.shift = tidy_near(by),
            Change::Rotate { axis, degrees } | Change::Place { axis, degrees, .. }
                if axis.is_finite() && degrees.is_finite() =>
            {
                let axis = axis.as_dvec3().try_normalize();
                let axis = axis.ok_or("Turn around an axis that is not 0 0 0.")?;
                let degrees = degrees % 360.0;
                step.linear = DMat3::from_axis_angle(axis, degrees.to_radians());
                step.how = How::Tilt;
                if axis.z.abs() > 1.0 - 1e-12 {
                    let degrees = degrees * axis.z.signum();
                    let quarters = degrees / 90.0;
                    let is_whole = (quarters - quarters.round()).abs() < 1e-9;
                    let quarters = is_whole.then(|| quarters.round().rem_euclid(4.0) as usize);
                    if let Some(quarters) = quarters {
                        // Without the digits of a sine that is almost 0.
                        let x = [DVec3::X, DVec3::Y, DVec3::NEG_X, DVec3::NEG_Y][quarters];
                        step.linear = DMat3::from_cols(x, DVec3::Z.cross(x), DVec3::Z);
                    }
                    step.how = How::Turn(degrees, quarters);
                }
            }
            Change::Scale { by, axes } if by.is_finite() => {
                if by.min_element() <= 0.0 {
                    return Err("Scale by numbers above 0.");
                }
                let is_uniform = by == Vec3::splat(by.x);
                let by = tidy_near(by);
                step.how = How::Scale(is_uniform.then_some(by.x));
                step.linear = DMat3::from_diagonal(by);
                if axes == Axes::Own && !is_uniform {
                    let [x, y, z] = own.map(|axis| axis.as_dvec3().normalize_or_zero());
                    let own = DMat3::from_cols(x, y, z);
                    step.linear = own * step.linear * own.transpose();
                }
            }
            _ => return Err(NOT_FINITE),
        }
        if let Change::Place { by, .. } = *change {
            if !by.is_finite() {
                return Err(NOT_FINITE);
            }
            step.shift = tidy_near(by);
        }
        Ok(step)
    }

    fn is_nothing(&self) -> bool {
        self.linear == DMat3::IDENTITY && self.shift == DVec3::ZERO
    }

    fn place(&self, p: DVec3) -> DVec3 {
        match self.how {
            How::Move => p + self.shift,
            _ => self.around + self.linear * (p - self.around) + self.shift,
        }
    }

    /// The same as a map should write it.
    fn written(&self, p: DVec3) -> DVec3 {
        self.tidy(self.place(p), p)
    }

    /// What was calculated without rounding keeps its digits. So does what stays.
    fn tidy(&self, new: DVec3, old: DVec3) -> DVec3 {
        if let How::Move | How::Turn(_, Some(_)) = self.how {
            return new;
        }
        let is_same = (new - old)
            .abs()
            .cmple(DVec3::splat(NEAR) + old.abs() * 1e-7);
        DVec3::select(is_same, old, few_digits(new))
    }

    /// Whether all axes stay the same or change places.
    fn keeps_boxes(&self) -> bool {
        !matches!(self.how, How::Turn(_, None) | How::Tilt)
    }

    /// How many times as large something with this rotation gets along its own axes. None
    /// if it would be no box any more.
    fn stretch(&self, rotation: DMat3) -> Option<DVec3> {
        if !matches!(self.how, How::Scale(_)) {
            return Some(DVec3::ONE);
        }
        let own = rotation.transpose() * self.linear * rotation;
        let by = DVec3::new(own.x_axis.x, own.y_axis.y, own.z_axis.z);
        let off = own - DMat3::from_diagonal(by);
        let is_box = off
            .to_cols_array()
            .iter()
            .all(|n| n.abs() < 1e-6 * by.max_element());
        is_box.then_some(by)
    }
}

/// Something on a line of the map.
pub struct Thing<'a> {
    pub shape: ShapeLine<'a>,
    /// What the map read there, and what the game knows about it.
    pub entity: Option<(&'a Entity, &'a [Property])>,
}

pub fn things<'a>(
    lines: &BTreeSet<usize>,
    (map, text): (&'a Map, &'a str),
    types: &'a EntityTypes,
) -> Result<BTreeMap<usize, Thing<'a>>, String> {
    let texts: Vec<&str> = text.lines().collect();
    let entities = map.entities.iter();
    let entities: BTreeMap<_, _> = entities.map(|entity| (entity.line, entity)).collect();
    let things = with_shapes(map, lines).into_iter().map(|line| {
        let text = line.checked_sub(1).and_then(|i| texts.get(i));
        let shape = text.and_then(|text| ShapeLine::new(text));
        let is_known = |shape: &ShapeLine| match shape.kind {
            "box" | "wedge" | "cylinder" | "arch" | "sphere" | "water" | "ladder" | "force" => {
                shape.corners().is_some()
            }
            "model" => shape.at().is_some(),
            "hull" | "light" | "sprite" | "mark" | "spawn" | "path" => true,
            _ if shape.follows_path() => true,
            "entity" => entities.contains_key(&Some(line)),
            _ => false,
        };
        let shape = shape.filter(is_known).ok_or_else(|| {
            format!("Line {line} has nothing that can be moved, turned or scaled.")
        })?;
        // If the path moves too, it needs nothing else.
        let path = map.followed_by(line);
        if let Some(path) = path.filter(|path| path.line.is_none_or(|line| !lines.contains(&line)))
        {
            return Err(format!(
                "Line {line} follows the path {}, so it can only be moved, turned or scaled \
                 together with it.",
                path.name
            ));
        }
        let entity = entities.get(&Some(line)).map(|entity| {
            let known = types.get(&entity.type_name);
            (*entity, known.map_or(&[][..], EntityType::properties))
        });
        Ok((line, Thing { shape, entity }))
    });
    things.collect()
}

/// What a value of an entity says about places and directions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Says {
    /// A corner of its area.
    Corner,
    Place,
    Way,
    Facing,
}

impl Thing<'_> {
    fn says(&self, line: usize, why: &str) -> String {
        let name = match (self.shape.kind, self.entity) {
            ("spawn", _) => "player start",
            (_, Some((entity, _))) => &entity.type_name,
            (kind, _) => kind,
        };
        format!("The {name} on line {line} {why}.")
    }

    /// Why nothing like it can be changed so, whatever its numbers are.
    fn refusal(&self, step: &Step) -> Option<&'static str> {
        let is_box = match self.shape.kind {
            "water" | "ladder" | "force" => true,
            "spawn" => return matches!(step.how, How::Tilt).then_some(UPRIGHT),
            "entity" => {
                let has = |says| self.values().iter().any(|(_, other)| *other == says);
                let faces =
                    has(Says::Facing) || self.defaults().any(|(_, says)| says == Says::Facing);
                if faces && matches!(step.how, How::Tilt) {
                    return Some(UPRIGHT);
                }
                has(Says::Corner)
            }
            "light" | "hull" => false,
            "path" => return matches!(step.how, How::Scale(None)).then_some(BENDS),
            _ if self.shape.follows_path() => {
                return match step.how {
                    How::Tilt => Some(LEVEL),
                    How::Scale(_) => Some(NO_SIZE),
                    _ => None,
                };
            }
            "model" if angles(&self.shape).is_none() => return Some(NO_NUMBERS),
            "model" => return matches!(step.how, How::Scale(None)).then_some(EVENLY),
            "mark" => return matches!(step.how, How::Scale(None)).then_some(SQUARE),
            "sprite" => {
                let by = step.stretch(DMat3::IDENTITY);
                return by.is_none_or(|by| by.x != by.y).then_some(FACES_US);
            }
            _ => {
                let Some(angles) = angles(&self.shape) else {
                    return Some(NO_NUMBERS);
                };
                return step.stretch(rotation(angles)).is_none().then_some(TURNED);
            }
        };
        (is_box && !step.keeps_boxes()).then_some(QUARTERS)
    }

    /// Whether only the place of something alone could change, which is the middle itself.
    /// An entity without a place has not even that.
    fn is_idle(&self, step: &Step) -> bool {
        let has = |wanted: &[Says]| {
            let mut all = self.values().into_iter().map(|(_, says)| says);
            let mut defaults = self.defaults().map(|(_, says)| says);
            all.any(|says| wanted.contains(&says)) || defaults.any(|says| wanted.contains(&says))
        };
        match (self.shape.kind, &step.how) {
            ("entity", How::Move) => !has(&[Says::Corner, Says::Place]),
            ("entity", How::Scale(_)) => !has(&[Says::Corner, Says::Way]),
            ("entity", _) => !has(&[Says::Corner, Says::Way, Says::Facing]),
            ("light", How::Turn(..) | How::Tilt) => self.shape.spot().is_none(),
            ("light", How::Scale(by)) => by.is_none(),
            ("sprite", How::Turn(..) | How::Tilt) => true,
            ("spawn", How::Scale(_)) => true,
            _ => false,
        }
    }

    fn changed(
        &self,
        step: &Step,
        at: (&Map, usize),
        is_alone: bool,
    ) -> Result<String, &'static str> {
        let shape = &self.shape;
        let edits = match shape.kind {
            "entity" => return self.changed_entity(step),
            "light" => changed_light(shape, step, is_alone)?,
            "spawn" => {
                let mut edits = shape.with_points(|_, p| step.written(p));
                if let How::Turn(degrees, _) = step.how {
                    let facing = shape.number("facing", 0.0).ok_or(NO_NUMBERS)?;
                    edits.extend(with_angle(shape, "facing", facing, facing + degrees));
                }
                edits
            }
            "hull" => return changed_hull(shape, step, at),
            "model" => changed_model(shape, step)?,
            "sprite" => changed_sprite(shape, step)?,
            "mark" => changed_mark(shape, step)?,
            "path" => changed_path(shape, step)?,
            _ if shape.follows_path() => Vec::new(),
            _ => return changed_box(shape, step),
        };
        checked(shape.replaced(edits))
    }

    fn changed_entity(&self, step: &Step) -> Result<String, &'static str> {
        let shape = &self.shape;
        let mut edits = Vec::new();
        let values = self.values();
        for (i, says) in &values {
            if *says == Says::Facing {
                let facing = self.entity.and_then(|(entity, _)| {
                    let (_, value) = entity.properties.get(*i)?;
                    value.trim().parse::<f64>().ok().filter(|n| n.is_finite())
                });
                if let (Some(old), How::Turn(degrees, _)) = (facing, &step.how) {
                    let new = self.facing(*i, old + degrees);
                    if (new - old).abs() > NEAR {
                        edits.extend(shape.with_value(*i, &angle_text(new)));
                    }
                }
                continue;
            }
            let Some(old) = shape.vector(*i) else {
                continue;
            };
            let new = match says {
                Says::Way => step.tidy(step.linear * old, old),
                _ => step.written(old),
            };
            if is_outside(new) {
                return Err(OUTSIDE);
            }
            if *says != Says::Corner {
                edits.extend(shape.with_vector(*i, new));
            }
        }
        let corners = values.iter().filter(|(_, says)| *says == Says::Corner);
        let corners: Vec<_> = corners
            .filter_map(|(i, _)| Some((*i, shape.vector(*i)?)))
            .collect();
        if let [(low, a), (high, b)] = corners[..] {
            let [new_a, new_b] = [a, b].map(|p| step.written(p));
            check_size((a - b).abs(), (new_a - new_b).abs())?;
            edits.extend(shape.with_vector(low, new_a.min(new_b)));
            edits.extend(shape.with_vector(high, new_a.max(new_b)));
        }
        for (property, says) in self.defaults() {
            match (&property.default, says, &step.how) {
                (Value::Vector(old), Says::Way, _) => {
                    let old = tidy_near(*old);
                    let new = step.tidy(step.linear * old, old);
                    if is_outside(new) {
                        return Err(OUTSIDE);
                    }
                    if new.as_vec3() != old.as_vec3() {
                        let text = new.to_array().map(number).join(" ");
                        edits.push(shape.with_new(&property.name, &text));
                    }
                }
                (Value::Number(old), Says::Facing, How::Turn(degrees, _)) => {
                    let new = allowed_angle(property, old + degrees);
                    edits.push(shape.with_new(&property.name, &angle_text(new)));
                }
                _ => {}
            }
        }
        Ok(shape.replaced(edits))
    }

    /// The angle for this value.
    fn facing(&self, value: usize, angle: f64) -> f64 {
        let property = self.entity.and_then(|(entity, known)| {
            let (name, _) = entity.properties.get(value)?;
            known.iter().find(|property| property.name == *name)
        });
        property.map_or(angle, |property| allowed_angle(property, angle))
    }

    /// Which of its values matter here, by their numbers in the line.
    pub fn values(&self) -> Vec<(usize, Says)> {
        let Some((entity, known)) = self.entity else {
            return Vec::new();
        };
        let written = entity.properties.iter().map(|(name, _)| name.as_str());
        let find = |wanted: &str| {
            let i = written.clone().position(|name| name == wanted)?;
            self.shape.vector(i).map(|_| i)
        };
        // As `editor_api::marks` reads them.
        let origin = find("origin").or_else(|| find("at"));
        let area = find("min").zip(find("max")).filter(|_| origin.is_none());
        let says = |(i, name): (usize, &str)| {
            if area.is_some_and(|(min, max)| i == min || i == max) {
                return Some((i, Says::Corner));
            }
            if origin == Some(i) {
                return Some((i, Says::Place));
            }
            let property = known.iter().find(|property| property.name == name)?;
            Some((i, meaning(property)?))
        };
        // The lower corner comes first.
        let mut values: Vec<_> = written.clone().enumerate().filter_map(says).collect();
        values.sort_by_key(|(i, _)| area.is_some_and(|(_, max)| *i == max));
        values
    }

    /// Directions that its line leaves out, so that it has those of its type.
    pub fn defaults(&self) -> impl Iterator<Item = (&Property, Says)> {
        let entity = self.entity.into_iter();
        entity.flat_map(|(entity, known)| {
            let is_written = |name: &str| entity.properties.iter().any(|(other, _)| other == name);
            let others = known.iter().filter(move |p| !is_written(&p.name));
            let others = others.filter_map(|p| Some((p, meaning(p)?)));
            // One that says nothing about a place has none.
            others.filter(|(_, says)| *says != Says::Place)
        })
    }
}

/// The same angle, within the range of its property if that has one.
fn allowed_angle(property: &Property, angle: f64) -> f64 {
    let [angle] = within_a_circle([angle]);
    let (min, max) = (property.allows.min, property.allows.max);
    let same = [angle, angle + 360.0, angle - 360.0];
    let fits = |angle: &f64| min.is_none_or(|n| *angle >= n) && max.is_none_or(|n| *angle <= n);
    same.into_iter().find(fits).unwrap_or(angle)
}

fn meaning(property: &Property) -> Option<Says> {
    let meaning = property.allows.meaning;
    match meaning.filter(|_| property.role != Role::State)? {
        Meaning::Place => Some(Says::Place),
        Meaning::Way => Some(Says::Way),
        Meaning::Facing => Some(Says::Facing),
        _ => None,
    }
}

/// Alone, a spotlight shines at the same place wherever it goes, and only turning it
/// lets it point somewhere else.
fn changed_light(
    shape: &ShapeLine,
    step: &Step,
    is_alone: bool,
) -> Result<Vec<Edit>, &'static str> {
    let is_turned = matches!(step.how, How::Turn(..) | How::Tilt);
    let place = |name, p| match name {
        Name::Toward if is_alone && !is_turned => p,
        _ => step.written(p),
    };
    let mut edits = shape.with_points(place);
    if let How::Scale(Some(by)) = step.how {
        let old = shape.number("radius", 1.0).ok_or(NO_NUMBERS)?;
        let new = few_digits(DVec3::splat(old * by)).x;
        if !(THIN..=f64::from(MAX_COORDINATE)).contains(&new) {
            return Err("would have a radius that is not from 0.01 to 1000 m");
        }
        edits.extend(shape.set("radius", &number(new)));
    }
    let new = shape.replaced(edits.clone());
    let spot = ShapeLine::new(&new).and_then(|new| new.spot());
    match spot.is_some_and(|(at, toward)| at == toward) {
        true => Err("would be at the place that it shines at"),
        false => Ok(edits),
    }
}

fn changed_path(shape: &ShapeLine, step: &Step) -> Result<Vec<Edit>, &'static str> {
    let mut edits = shape.with_points(|_, p| step.written(p));
    if let How::Scale(Some(by)) = step.how {
        let new = |old| few_digits(DVec3::splat(old * by)).x;
        edits.extend(shape.with_radii(new).ok_or(NO_NUMBERS)?);
    }
    Ok(edits)
}

/// It turns and grows around its own origin, which moves as any other point.
fn changed_model(shape: &ShapeLine, step: &Step) -> Result<Vec<Edit>, &'static str> {
    let mut edits = shape.with_points(|_, p| step.written(p));
    edits.extend(with_turn(shape, step, angles(shape).ok_or(NO_NUMBERS)?));
    if let How::Scale(Some(by)) = step.how {
        let old = shape.number("scale", 1.0).ok_or(NO_NUMBERS)?;
        let new = few_digits(DVec3::splat(old * by)).x;
        if !(MIN_SCALE..=MAX_SCALE).contains(&(new as f32)) {
            return Err("would have a scale that is not from 0.01 to 100");
        }
        edits.extend(shape.set("scale", &number(new)));
    }
    Ok(edits)
}

/// It faces the camera however it turns.
fn changed_sprite(shape: &ShapeLine, step: &Step) -> Result<Vec<Edit>, &'static str> {
    let mut edits = shape.with_points(|_, p| step.written(p));
    if let How::Scale(_) = step.how {
        let by = step.stretch(DMat3::IDENTITY).ok_or(FACES_US)?;
        let width = shape.number("size", 1.0).ok_or(NO_NUMBERS)?;
        let height = shape.number("height", width).ok_or(NO_NUMBERS)?;
        edits.extend(with_size(shape, "size", width * by.x)?);
        if shape.value("height").is_some() || by.x != by.z {
            edits.extend(with_size(shape, "height", height * by.z)?);
        }
    }
    Ok(edits)
}

fn changed_mark(shape: &ShapeLine, step: &Step) -> Result<Vec<Edit>, &'static str> {
    let mut edits = shape.with_points(|_, p| step.written(p));
    match step.how {
        How::Move | How::Scale(None) => {}
        How::Scale(Some(by)) => {
            let old = shape.number("size", 1.0).ok_or(NO_NUMBERS)?;
            edits.extend(with_size(shape, "size", old * by)?);
        }
        How::Turn(..) | How::Tilt => {
            let old = shape.facing().ok_or(NO_NUMBERS)?;
            let turn = shape.number("turn", 0.0).ok_or(NO_NUMBERS)?;
            let new = step.linear * old;
            let new = match step.how {
                How::Turn(_, Some(_)) if old.length() > 0.1 => new,
                // Each of its numbers can be at most 1.
                _ => step.tidy(new.normalize(), old),
            };
            edits.extend(shape.with_facing(new));
            // What is up for a mark depends on where it looks, so its turn makes up for that.
            let right = step.linear * Mark::axes(old, turn).0;
            let (x, y) = Mark::axes(new, turn);
            let more = right.dot(y).atan2(right.dot(x)).to_degrees();
            // The rest comes from rounding.
            let more = (more * 1e3).round() / 1e3;
            edits.extend(with_angle(shape, "turn", turn, turn + more));
        }
    }
    Ok(edits)
}

/// Gives a sprite or a mark another size.
fn with_size(shape: &ShapeLine, name: &str, new: f64) -> Result<Vec<Edit>, &'static str> {
    let new = few_digits(DVec3::splat(new)).x;
    if !(MIN_PICTURE..=MAX_PICTURE).contains(&(new as f32)) {
        return Err("would have a size that is not from 0.05 to 100 m");
    }
    Ok(shape.set(name, &number(new)))
}

fn changed_hull(
    shape: &ShapeLine,
    step: &Step,
    (map, line): (&Map, usize),
) -> Result<String, &'static str> {
    if let How::Turn(_, Some(quarters)) = step.how {
        let turned = with_quarters(shape, quarters).ok_or(NO_NUMBERS)?;
        let turned = ShapeLine::new(&turned).ok_or(NO_NUMBERS)?;
        return checked(turned.replaced(turned.with_hull_points(|p| step.written(p))));
    }
    let mut edits = shape.with_hull_points(|p| step.written(p));
    if matches!(step.how, How::Move) {
        return checked(shape.replaced(edits));
    }
    if matches!(step.how, How::Scale(_)) {
        let size = |place: &dyn Fn(DVec3) -> DVec3| {
            let min = shape.hull_points().map(place).fold(DVec3::MAX, DVec3::min);
            let max = shape.hull_points().map(place).fold(DVec3::MIN, DVec3::max);
            max - min
        };
        check_size(size(&|p| p), size(&|p| step.place(p)))?;
    }
    // Its sides look another way now, and need other names.
    let old = Solid::of(map, line).pop().ok_or(NO_NUMBERS)?;
    let corners = old.corners.iter().map(|p| step.written(*p)).collect();
    let numbers: Vec<usize> = (0..old.corners.len()).collect();
    let (new, normals) = old
        .with_corners(corners, &numbers)
        .map_err(|why| match why {
            solid::OUTSIDE => OUTSIDE,
            _ => "would get flat or lose a corner",
        })?;
    edits.extend(shape.with_sides(|word| new.names_again(word, &normals)));
    checked(shape.replaced(edits))
}

/// Shapes with `min` and `max`, and also water, ladders and forces.
fn changed_box(shape: &ShapeLine, step: &Step) -> Result<String, &'static str> {
    let (min, max) = shape.corners().ok_or(NO_NUMBERS)?;
    let angles = angles(shape).ok_or(NO_NUMBERS)?;
    if let How::Turn(_, Some(quarters)) = step.how {
        let is_straight = !shape.is_turned();
        if let Some(turned) = with_quarters(shape, quarters).filter(|_| is_straight) {
            let turned = ShapeLine::new(&turned).ok_or(NO_NUMBERS)?;
            let (a, b) = (step.written(min), step.written(max));
            return checked(turned.replaced(turned.with_corners(a.min(b), a.max(b))));
        }
        if is_volume(shape) {
            return Err(NO_NUMBERS);
        }
    }
    let old = rotation(angles);
    let by = step.stretch(old).ok_or(TURNED)?;
    let (size, middle) = (max - min, step.place((min + max) / 2.0));
    let new = size * by;
    check_size(size, new)?;
    let low = step.tidy(middle - new / 2.0, min);
    let high = step.tidy(middle + new / 2.0, max);
    let mut edits = shape.with_corners(low, high);
    edits.extend(with_turn(shape, step, angles));
    if shape.kind == "arch" {
        edits.extend(with_thickness(shape, by, new)?);
    }
    checked(shape.replaced(edits))
}

/// An arch is as thick everywhere, so it gets thicker only if its ring stays as round as
/// it was.
fn with_thickness(shape: &ShapeLine, by: DVec3, size: DVec3) -> Result<Vec<Edit>, &'static str> {
    let old = shape.number("thickness", 0.0).ok_or(NO_NUMBERS)?;
    let [a, b] = match shape.along() {
        "x" => [1, 2],
        "y" => [0, 2],
        _ => [0, 1],
    };
    let is_round = (by[a] - by[b]).abs() < NEAR;
    let new = match is_round && (by[a] - 1.0).abs() > NEAR {
        true => few_digits(DVec3::splat(old * by[a])).x,
        false => old,
    };
    if new < THIN && new < old {
        return Err(TOO_THIN);
    }
    if size[a].min(size[b]) / 2.0 - new < 0.001 {
        return Err("would be narrower than its own walls");
    }
    Ok(match new == old {
        true => Vec::new(),
        false => shape.set("thickness", &number(new)),
    })
}

/// The line with other directions, but the same points. None if other numbers can't say
/// the same shape.
fn with_quarters(shape: &ShapeLine, quarters: usize) -> Option<String> {
    let steps = [&[][..], &[true], &[true, true], &[false]][quarters % 4];
    let mut text = shape.text.to_owned();
    for to_left in steps {
        let line = ShapeLine::new(&text)?;
        if !line.can_swap(*to_left)? {
            return None;
        }
        text = line.replaced(line.with_other_directions(*to_left)?);
    }
    Some(text)
}

/// The line, if the map can have its points.
fn checked(line: String) -> Result<String, &'static str> {
    let shape = ShapeLine::new(&line).ok_or(NO_NUMBERS)?;
    if shape.reach() as f32 > MAX_COORDINATE {
        return Err(OUTSIDE);
    }
    if let Some((min, max)) = shape.corners() {
        // As the map format reads them. Far from the middle, it can't tell small sizes.
        let size = max.as_vec3() - min.as_vec3();
        let least = match shape.kind {
            "water" => MIN_WATER,
            _ => f32::MIN_POSITIVE,
        };
        if size.min_element() < least {
            return Err(TOO_THIN);
        }
    }
    Ok(line)
}

fn check_size(old: DVec3, new: DVec3) -> Result<(), &'static str> {
    let is_thin = new.cmplt(DVec3::splat(THIN - NEAR)) & new.cmplt(old - NEAR * THIN);
    match is_thin.any() {
        true => Err(TOO_THIN),
        false => Ok(()),
    }
}

fn is_outside(p: DVec3) -> bool {
    p.as_vec3().abs().max_element() > MAX_COORDINATE
}

const ANGLES: [&str; 3] = ["turn", "pitch", "roll"];

fn angles(shape: &ShapeLine) -> Option<[f64; 3]> {
    let [turn, pitch, roll] = ANGLES.map(|name| shape.number(name, 0.0));
    Some([turn?, pitch?, roll?])
}

/// As the map format turns a shape: around X, then Y, then Z.
fn rotation(angles: [f64; 3]) -> DMat3 {
    let [turn, pitch, roll] = angles.map(f64::to_radians);
    DMat3::from_rotation_z(turn) * DMat3::from_rotation_y(pitch) * DMat3::from_rotation_x(roll)
}

/// The angles that give a rotation, in degrees. Two ways are always the same, and this
/// is the shorter one.
fn angles_of(rotation: DMat3) -> [f64; 3] {
    let (x, y, z) = (rotation.x_axis, rotation.y_axis, rotation.z_axis);
    let level = x.x.hypot(x.y);
    let pitch = (-x.z).atan2(level);
    // If X points straight up or down, turning and rolling are the same.
    if level < 1e-7 {
        return [(-y.x).atan2(y.y), pitch, 0.0].map(f64::to_degrees);
    }
    let first = [x.y.atan2(x.x), pitch, y.z.atan2(z.z)].map(f64::to_degrees);
    let across = |angle: f64| {
        if angle > 0.0 {
            angle - 180.0
        } else {
            angle + 180.0
        }
    };
    let second = [across(first[0]), across(-first[1]), across(first[2])];
    let length = |angles: [f64; 3]| {
        let used = angles.iter().filter(|angle| angle.abs() > NEAR).count();
        (used, angles.iter().map(|angle| angle.abs()).sum::<f64>())
    };
    let (a, b) = (length(first), length(second));
    let is_shorter = b.0 < a.0 || b.0 == a.0 && b.1 < a.1 - NEAR;
    if is_shorter { second } else { first }
}

/// Changes the angles of something as a step turns it.
fn with_turn(shape: &ShapeLine, step: &Step, old: [f64; 3]) -> Vec<Edit> {
    let new = match step.how {
        How::Turn(degrees, _) => [old[0] + degrees, old[1], old[2]],
        How::Tilt => angles_of(step.linear * rotation(old)),
        How::Move | How::Scale(_) => old,
    };
    let names = ANGLES.into_iter().enumerate();
    let edits = names.flat_map(|(i, name)| with_angle(shape, name, old[i], new[i]));
    edits.collect()
}

fn with_angle(shape: &ShapeLine, name: &str, old: f64, new: f64) -> Vec<Edit> {
    let [new] = within_a_circle([new]);
    match (new - old).abs() > NEAR {
        true => shape.set(name, &angle_text(new)),
        false => Vec::new(),
    }
}

/// With four digits if it is almost that.
pub fn angle_text(angle: f64) -> String {
    let short = (angle * 1e4).round() / 1e4;
    number(if (short - angle).abs() < 2e-6 {
        short
    } else {
        angle
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_api::ModelShape;
    use std::sync::Arc;
    use world::EntityType;

    const START: &str = "isotope-map 1\nspawn at 0 0 0 # start\n";

    fn types() -> EntityTypes {
        let mut types = EntityTypes::default();
        let door = EntityType::new("door", "")
            .property("move", Vec3::new(1.0, 0.0, 2.0), "")
            .means(Meaning::Way);
        let gate = EntityType::new("gate", "")
            .property("min", Vec3::ZERO, "")
            .means(Meaning::Place)
            .property("max", Vec3::ZERO, "")
            .means(Meaning::Place)
            .property("exit", Vec3::ZERO, "")
            .means(Meaning::Place);
        let lamp = EntityType::new("lamp", "")
            .property("way", 0.0, "")
            .means(Meaning::Facing)
            .property("speed", 90.0, "");
        for new in [door, gate, lamp, EntityType::new("relay", "")] {
            types.register(new).unwrap();
        }
        types
    }

    fn parse(text: &str) -> Map {
        map_text::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{text}"))
    }

    /// The whole map after a change of these lines. It is always one that can be read.
    fn change_all(
        text: &str,
        lines: &[usize],
        change: Change,
        around: Vec3,
    ) -> Result<String, String> {
        let lines = lines.iter().copied().collect();
        let map = parse(text);
        let new = changed(&lines, (&map, text), &types(), &change, around)?;
        let all = text.lines().enumerate().map(|(i, line)| {
            let new = new.get(&(i + 1)).map_or(line, String::as_str);
            format!("{new}\n")
        });
        let all: String = all.collect();
        parse(&all);
        Ok(all)
    }

    /// The same for a map with only this line.
    fn change_one(line: &str, change: Change, around: Vec3) -> Result<String, String> {
        let all = change_all(&format!("{START}{line}\n"), &[3], change, around)?;
        Ok(all.lines().nth(2).unwrap().into())
    }

    fn turn(axis: Vec3, degrees: f64) -> Change {
        Change::Rotate { axis, degrees }
    }

    fn scale(by: [f32; 3], axes: Axes) -> Change {
        let by = by.into();
        Change::Scale { by, axes }
    }

    /// The corners, the direction and the texture of every face of a map.
    fn faces(text: &str) -> Vec<(Vec<DVec3>, DVec3, String)> {
        let map = parse(text);
        let faces = brushes(&map).flat_map(|brush| brush.faces());
        let faces = faces.map(|face| {
            let corners = face.corners().iter().map(|p| p.as_dvec3()).collect();
            let texture = map.textures[face.paint.texture].clone();
            (corners, face.plane.normal.as_dvec3(), texture)
        });
        faces.collect()
    }

    /// Whether every face went where it should, with its texture.
    fn check(before: &str, after: &str, linear: DMat3, place: impl Fn(DVec3) -> DVec3) {
        let (old, new) = (faces(before), faces(after));
        assert_eq!(old.len(), new.len(), "{before}{after}");
        for (corners, normal, texture) in old {
            let normal = (linear.inverse().transpose() * normal).normalize();
            let is_there = new.iter().any(|(others, other, name)| {
                let has = |p: &DVec3| others.iter().any(|q| q.distance(place(*p)) < 5e-4);
                *name == texture && other.distance(normal) < 2e-3 && corners.iter().all(has)
            });
            assert!(
                is_there,
                "no {texture} to {normal} from {corners:?}\n{before}{after}"
            );
        }
    }

    const SHAPES: [&str; 16] = [
        "box min 1 2 0 max 5 3 2 texture a on +x b on -y c tile-on +z 0.7 on +z d # e",
        "box min 1 2 0 max 5 3 2 texture a on +x b turn 20 pitch 30 roll 5",
        "box min 1 2 0 max 5 3 2 texture a on +x b turn -300",
        "box min 1 2 0 max 5 3 2 texture a on +x b pitch 90 roll 40",
        "wedge min 1 2 0 max 5 3 2 texture a on slope b rises -y",
        "wedge min 1 2 0 max 5 3 2 texture a on slope b drops +x roll 200",
        "sphere min 1 2 0 max 5 3 2 texture a sides 8",
        "sphere min 1 2 0 max 5 3 2 texture a sides 5 pitch -50",
        "cylinder min 1 2 0 max 5 3 2 texture a",
        "cylinder min 1 2 0 max 5 3 2 texture a sides 7 along x top 0.5",
        "cylinder min 1 2 0 max 5 3 2 texture a sides 6 along y turn 12 roll 33",
        "arch min 1 2 0 max 5 4 2 texture a from 20 to 200 thickness 0.2",
        "arch min 1 2 0 max 5 4 2 texture a from 0 to 180 thickness 0.2 along x",
        "arch min 1 2 0 max 5 4 2 texture a from 0 to 360 thickness 0.2 along y turn 9",
        "hull at 0 0 0 at 2 0 0 at 0 1 0 at 0.3 0.3 3 at 1 1 1 texture a on -z b on -1,0,0.1 c # d",
        "hull at 1 0 0 at 3 0 0 at 1 2 0 at 3 2 0 at 1 0 1 at 1 2 1 texture a on 1,0,2 b tile-on 1,0,2 1",
    ];

    /// The same numbers at every run, from -1 to 1.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            (self.0 >> 33) as f32 / (1u64 << 30) as f32 - 1.0
        }

        fn vector(&mut self) -> Vec3 {
            Vec3::new(self.next(), self.next(), self.next())
        }
    }

    #[test]
    fn every_shape_moves_and_turns_as_a_whole() {
        let mut random = Random(7);
        for line in SHAPES {
            let text = format!("{START}{line}\n");
            let by = (random.vector() * 1000.0).round() / 100.0;
            let moved = change_all(&text, &[3], Change::Move(by), Vec3::ZERO).unwrap();
            check(&text, &moved, DMat3::IDENTITY, |p| p + by.as_dvec3());

            let mut turns: Vec<_> = (0..12)
                .map(|_| (random.vector(), f64::from(random.next()) * 400.0))
                .collect();
            for axis in Vec3::AXES {
                for degrees in [90.0, 180.0, 270.0, -90.0, 45.0, 450.0] {
                    turns.extend([(axis, degrees), (-axis, degrees)]);
                }
            }
            for (axis, degrees) in turns {
                let around = random.vector() * 4.0;
                let linear =
                    DMat3::from_axis_angle(axis.as_dvec3().normalize(), degrees.to_radians());
                let around_exact = around.as_dvec3();
                let new = change_all(&text, &[3], turn(axis, degrees), around).unwrap();
                check(&text, &new, linear, |p| {
                    around_exact + linear * (p - around_exact)
                });
                // Once more, from angles that no person wrote.
                let again = change_all(&new, &[3], turn(axis, degrees), around).unwrap();
                check(&new, &again, linear, |p| {
                    around_exact + linear * (p - around_exact)
                });
            }
        }
    }

    #[test]
    fn every_shape_scales_along_its_own_axes() {
        let mut random = Random(3);
        for line in SHAPES {
            let text = format!("{START}{line}\n");
            let lines = BTreeSet::from([3]);
            let own = axes(&lines, &text, Axes::Own).map(|axis| axis.as_dvec3());
            let own = DMat3::from_cols(own[0], own[1], own[2]);
            for i in 0..8 {
                let mut by = Vec3::ONE + random.vector() * 0.7;
                // The walls of an arch have one thickness.
                if line.contains("along x") {
                    by.z = by.y;
                } else if line.contains("along y") {
                    by.z = by.x;
                } else if line.contains("arch") {
                    by.y = by.x;
                }
                if i == 0 {
                    by = Vec3::splat(1.5);
                }
                let around = random.vector() * 4.0;
                let exact = around.as_dvec3();
                let linear = own * DMat3::from_diagonal(by.as_dvec3()) * own.transpose();
                let change = scale(by.to_array(), Axes::Own);
                let new = change_all(&text, &[3], change, around).unwrap();
                check(&text, &new, linear, |p| exact + linear * (p - exact));
                let is_refused = change_all(&text, &[3], scale(by.to_array(), Axes::World), around);
                let is_turned = own != DMat3::IDENTITY;
                assert_eq!(is_refused.is_err(), is_turned && i > 0, "{line}");
            }
        }
    }

    #[test]
    fn the_middle_of_a_shape_stays_while_it_turns() {
        for line in SHAPES.into_iter().filter(|line| !line.starts_with("hull")) {
            let mut text = format!("{START}{line}\n");
            let lines = BTreeSet::from([3]);
            let start = middle((&parse(&text), &text), &lines).unwrap();
            for i in 0..20 {
                let around = middle((&parse(&text), &text), &lines).unwrap();
                assert!(around.distance(start) < 1e-3, "{text}");
                let axis = [Vec3::Z, Vec3::ONE, Vec3::X][i % 3];
                text = change_all(&text, &[3], turn(axis, 37.0), around).unwrap();
            }
        }
    }

    const MODELS: [&str; 4] = [
        "model at at 1 2 0.5",
        "model a at 1 2 0.5 turn 20 pitch 30 roll 5 scale 1.5 animation \"at 1 2 3\" solid box # b",
        "model a at 1 2 0.5 pitch 90 roll 40",
        "model a/b scale 0.3 turn -300 at 1 2 0.5",
    ];

    /// Whether the only model of a map went where it should.
    fn check_model(before: &str, after: &str, place: impl Fn(DVec3) -> DVec3) {
        let [old, new] = [before, after].map(|text| parse(text).models[0].transform());
        for p in [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z] {
            let [old, new] = [old, new].map(|at| at.transform_point3(p).as_dvec3());
            let off = new.distance(place(old));
            assert!(off < 2e-4, "{off}\n{before}{after}");
        }
    }

    #[test]
    fn a_model_moves_turns_and_grows_as_a_whole() {
        let mut random = Random(5);
        for line in MODELS {
            let text = format!("{START}{line}\n");
            let change = |text: &str, change, around| change_all(text, &[3], change, around);
            let by = (random.vector() * 1000.0).round() / 100.0;
            let moved = change(&text, Change::Move(by), Vec3::ZERO).unwrap();
            check_model(&text, &moved, |p| p + by.as_dvec3());

            let mut turns: Vec<_> = (0..12)
                .map(|_| (random.vector(), f64::from(random.next()) * 400.0))
                .collect();
            for axis in Vec3::AXES {
                turns.extend([90.0, 180.0, -90.0, 45.0].map(|degrees| (axis, degrees)));
            }
            for (axis, degrees) in turns {
                let around = random.vector() * 4.0;
                let exact = around.as_dvec3();
                let linear =
                    DMat3::from_axis_angle(axis.as_dvec3().normalize(), degrees.to_radians());
                let place = |p| exact + linear * (p - exact);
                let new = change(&text, turn(axis, degrees), around).unwrap();
                check_model(&text, &new, place);
                let again = change(&new, turn(axis, degrees), around).unwrap();
                check_model(&new, &again, place);
            }

            for axes in [Axes::Own, Axes::World] {
                let around = random.vector() * 4.0;
                let exact = around.as_dvec3();
                let new = change(&text, scale([1.7; 3], axes), around).unwrap();
                check_model(&text, &new, |p| exact + 1.7f32 as f64 * (p - exact));
                let why = change(&text, scale([2.0, 1.0, 1.0], axes), around).unwrap_err();
                assert!(why.contains("all three axes alike"), "{why}");
            }
        }
    }

    #[test]
    fn a_single_model_turns_around_its_origin_and_others_around_their_box() {
        let text = format!("{START}model a at 5 0 1 turn 90 scale 2\nmodel a at 9 9 9\n");
        let mut map = parse(&text);
        // Its file reaches only to one side of the origin.
        let shape = Arc::new(ModelShape {
            min: Vec3::ZERO,
            max: Vec3::new(3.0, 1.0, 1.0),
            opaque: Vec::new(),
        });
        map.models[0].shape = Some(shape);
        let middle = |lines: &[usize]| {
            let lines = lines.iter().copied().collect();
            middle((&map, &text), &lines).unwrap()
        };
        assert_eq!(middle(&[3]), Vec3::new(5.0, 0.0, 1.0));
        // From 3 0 1 to 5 6 3, and a place without a shape.
        assert!(middle(&[3, 4]).abs_diff_eq(Vec3::new(6.0, 4.5, 5.0), 1e-5));

        // Its origin is still in the largest map, but not the rest.
        let lines = BTreeSet::from([3]);
        let to = |x: f32| {
            let change = Change::Move(Vec3::Y * x);
            changed(&lines, (&map, &text), &types(), &change, Vec3::ZERO)
        };
        assert_eq!(to(990.0).unwrap()[&3], "model a at 5 990 1 turn 90 scale 2");
        assert!(to(995.0).unwrap_err().contains("1000 m"));
        let own = axes(&lines, &text, Axes::Own);
        assert!(own[0].abs_diff_eq(Vec3::Y, 1e-6));
    }

    #[test]
    fn an_entity_brings_its_models() {
        let text = format!(
            "{START}model a at 1 0 0 entity gate\nentity door name gate move \"0 1 0\"\n\
             model a at 1 0 0\n"
        );
        let turned = change_all(&text, &[4], turn(Vec3::Z, 90.0), Vec3::ZERO).unwrap();
        let expected = text
            .replace("1 0 0 entity gate", "0 1 0 entity gate  turn 90")
            .replace("\"0 1 0\"", "\"-1 0 0\"");
        assert_eq!(turned, expected);
    }

    #[test]
    fn a_mark_turns_as_if_it_was_painted_on_its_wall() {
        let mut random = Random(7);
        // Also where its turn starts to count from another side: close to straight up.
        let facings = [
            "0 -1 0",
            "0.3 1 0.2",
            "0 0 1",
            "0 0 -1",
            "0.14 0 0.99",
            "0.2 0 0.98",
        ];
        for facing in facings {
            let text = format!("{START}mark at at 1 2 0.5 facing {facing} turn 20 size 2 # a\n");
            let mut turns = vec![(Vec3::Y, 8.0), (Vec3::X, -5.0)];
            for axis in Vec3::AXES {
                turns.extend([90.0, 180.0, -90.0, 45.0].map(|degrees| (axis, degrees)));
            }
            turns.extend((0..12).map(|_| (random.vector(), f64::from(random.next()) * 400.0)));
            for (axis, degrees) in turns {
                let around = random.vector() * 4.0;
                let linear =
                    DMat3::from_axis_angle(axis.as_dvec3().normalize(), degrees.to_radians());
                let new = change_all(&text, &[3], turn(axis, degrees), around).unwrap();
                let (old, new) = (&parse(&text).marks[0], &parse(&new).marks[0]);
                let ways = |mark: &Mark| {
                    let normal = mark.normal.as_dvec3();
                    let (right, up) = Mark::axes(normal, mark.turn.into());
                    [normal, right, up]
                };
                for (old, new) in ways(old).into_iter().zip(ways(new)) {
                    let off = new.distance(linear * old);
                    assert!(off < 1e-4, "{off}: {facing} by {degrees} around {axis}");
                }
                let place = old.position.as_dvec3() - around.as_dvec3();
                let place = around.as_dvec3() + linear * place;
                assert!(new.position.as_dvec3().distance(place) < 2e-4);
                assert_eq!(new.size, 2.0);
            }
        }
        // On a wall to the south, the right side of a picture is in the east.
        let (right, up) = Mark::axes(DVec3::NEG_Y, 0.0);
        assert!(right.distance(DVec3::X) < 1e-9 && up.distance(DVec3::Z) < 1e-9);
    }

    #[test]
    fn sprites_and_marks_change_their_numbers() {
        let around = Vec3::new(1.0, 0.0, 0.0);
        let twice = scale([2.0; 3], Axes::World);
        for (old, change, new) in [
            (
                "sprite at at 2 0 1 size 3 blend add # size 1",
                Change::Move(Vec3::X),
                "sprite at at 3 0 1 size 3 blend add # size 1",
            ),
            (
                "sprite a at 2 0 1 size 3",
                turn(Vec3::Z, 90.0),
                "sprite a at 1 1 1 size 3",
            ),
            ("sprite a at 2 0 1", twice, "sprite a at 3 0 2  size 2"),
            (
                "sprite a at 2 0 1 size 3 height 4",
                twice,
                "sprite a at 3 0 2 size 6 height 8",
            ),
            (
                "sprite a at 2 0 1 size 3",
                scale([1.0, 1.0, 2.0], Axes::World),
                "sprite a at 2 0 2 size 3  height 6",
            ),
            (
                "mark size at 2 0 1 facing -1 0 0 size 0.5 turn 30",
                Change::Move(Vec3::Y),
                "mark size at 2 1 1 facing -1 0 0 size 0.5 turn 30",
            ),
            (
                "mark a at 2 0 1 facing -1 0 0 turn 30",
                turn(Vec3::Z, 90.0),
                "mark a at 1 1 1 facing 0 -1 0 turn 30",
            ),
            (
                "mark a at 2 0 0 facing 0 0 1",
                turn(Vec3::Z, 90.0),
                "mark a at 1 1 0 facing 0 0 1  turn 90",
            ),
            (
                "mark a at 2 0 1 facing -1 0 0 size 0.5",
                twice,
                "mark a at 3 0 2 facing -1 0 0 size 1",
            ),
        ] {
            assert_eq!(change_one(old, change, around).unwrap(), new);
        }
        for (line, by, why) in [
            ("mark a at 0 0 0 facing 1 0 0", [2.0, 1.0, 1.0], "is square"),
            ("sprite a at 0 0 0", [2.0, 1.0, 1.0], "X and Y alike"),
            ("mark a at 0 0 0 facing 1 0 0", [0.04; 3], "0.05 to 100"),
            (
                "sprite a at 0 0 0 size 2 height 60",
                [2.0; 3],
                "0.05 to 100",
            ),
        ] {
            let error = change_one(line, scale(by, Axes::World), around).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn an_entity_brings_its_marks() {
        let text = format!(
            "{START}mark a at 1 0 1 facing 0 -1 0 entity gate\nentity door name gate move \"0 1 0\"\n\
             box min 0 0 0 max 2 1 2 texture a entity gate\nmark a at 1 0 1 facing 0 -1 0\n"
        );
        let moved = change_all(&text, &[4], Change::Move(Vec3::Z), Vec3::ZERO).unwrap();
        let expected = text
            .replace(
                "at 1 0 1 facing 0 -1 0 entity",
                "at 1 0 2 facing 0 -1 0 entity",
            )
            .replace("min 0 0 0 max 2 1 2", "min 0 0 1 max 2 1 3");
        assert_eq!(moved, expected);
        let turned = change_all(&text, &[4], turn(Vec3::Z, 90.0), Vec3::ZERO).unwrap();
        let expected = text
            .replace(
                "at 1 0 1 facing 0 -1 0 entity",
                "at 0 1 1 facing 1 0 0 entity",
            )
            .replace("\"0 1 0\"", "\"-1 0 0\"")
            .replace("min 0 0 0 max 2 1 2", "min -1 0 0 max 0 2 2");
        assert_eq!(turned, expected);
    }

    #[test]
    fn numbers_stay_easy_to_read() {
        let middle = Vec3::new(1.0, 0.5, 0.5);
        for (old, change, new) in [
            (
                "  box min 0 0 0.0  max 2 1 1.0  texture turn  on +x b # turn 1",
                turn(Vec3::Z, 90.0),
                "  box min 0.5 -0.5 0.0  max 1.5 1.5 1.0  texture turn  on +y b # turn 1",
            ),
            (
                "wedge min 0 0 0 max 2 1 1 rises +x texture a smooth# turn 9",
                turn(Vec3::Z, 30.0),
                "wedge min 0 0 0 max 2 1 1 rises +x texture a smooth  turn 30# turn 9",
            ),
            (
                "box min 0 0 0 max 2 1 1 texture a turn 350 pitch 5",
                turn(Vec3::NEG_Z, -20.0),
                "box min 0 0 0 max 2 1 1 texture a turn 10 pitch 5",
            ),
            (
                "box min 0 0 0 max 2 1 1 texture a",
                turn(Vec3::X, 90.0),
                "box min 0 0 0 max 2 1 1 texture a  roll 90",
            ),
            (
                "box min 0 0 0 max 2 1 1 texture a pitch 80",
                turn(Vec3::Y, 20.0),
                "box min 0 0 0 max 2 1 1 texture a pitch 100",
            ),
            (
                "wedge min 0 0 0 max 2 1 1 rises +x texture a",
                turn(Vec3::Z, 180.0),
                "wedge min 0 0 0 max 2 1 1 rises -x texture a",
            ),
            (
                "ladder min 0 0 0 max 2 1 1 facing 90 # up",
                turn(Vec3::Z, 270.0),
                "ladder min 0.5 -0.5 0 max 1.5 1.5 1 facing 0 # up",
            ),
            (
                "water min 0 0 0 max 2 1 1 current 1 0 0 texture a",
                turn(Vec3::Z, 90.0),
                "water min 0.5 -0.5 0 max 1.5 1.5 1 current 0 1 0 texture a",
            ),
            (
                "force min 0 0 0 max 2 1 1 throw 0 3 9 carry 1 0 0 gravity 0.5 # pad",
                turn(Vec3::Z, 90.0),
                "force min 0.5 -0.5 0 max 1.5 1.5 1 throw -3 0 9 carry 0 1 0 gravity 0.5 # pad",
            ),
            (
                "water min 0 0 0 max 2 1 1 texture a",
                scale([1.5, 1.0, 1.0], Axes::Own),
                "water min -0.5 0 0 max 2.5 1 1 texture a",
            ),
            (
                "arch min 0 0 0 max 2 1 1 from 0 to 90 thickness 0.1 texture a",
                scale([2.0, 1.0, 1.0], Axes::World),
                "arch min -1 0 0 max 3 1 1 from 0 to 90 thickness 0.1 texture a",
            ),
            (
                "arch min 0 0 0 max 2 1 1 from 0 to 90 thickness 0.1 texture a",
                scale([2.0; 3], Axes::World),
                "arch min -1 -0.5 -0.5 max 3 1.5 1.5 from 0 to 90 thickness 0.2 texture a",
            ),
            (
                "box min 0.33333 0 0 max 1.666667 1 1 texture a",
                Change::Move(Vec3::new(0.0, 0.1, 0.0)),
                "box min 0.33333 0.1 0 max 1.666667 1.1 1 texture a",
            ),
            (
                "model at  at 1 0.5 0.0 solid box  scale 1.50 # scale 3",
                turn(Vec3::X, 90.0),
                "model at  at 1 1 0.5 solid box  scale 1.50  roll 90 # scale 3",
            ),
            (
                "model a at 1 0.5 0.5",
                scale([0.7; 3], Axes::Own),
                "model a at 1 0.5 0.5  scale 0.7",
            ),
        ] {
            assert_eq!(change_one(old, change, middle).unwrap(), new);
        }
        // Nothing to do.
        let line = "box min 0.333333 0 0 max 2 1 1 texture a turn 5";
        for nothing in [
            Change::Move(Vec3::ZERO),
            turn(Vec3::ONE, 0.0),
            turn(Vec3::Z, 720.0),
            scale([1.0; 3], Axes::Own),
        ] {
            assert_eq!(change_one(line, nothing, middle).unwrap(), line);
        }
    }

    #[test]
    fn lights_and_player_starts_change_alone_or_with_others() {
        let spot = "light at 1 0 2.0 toward 1 1 0 radius 4 # lamp";
        let at = Vec3::new(1.0, 0.0, 2.0);
        for (change, expected) in [
            (
                Change::Move(Vec3::X),
                "light at 2 0 2.0 toward 1 1 0 radius 4 # lamp",
            ),
            (
                turn(Vec3::Z, 90.0),
                "light at 1 0 2.0 toward 0 0 0 radius 4 # lamp",
            ),
            (
                scale([0.5; 3], Axes::Own),
                "light at 1 0 2.0 toward 1 1 0 radius 2 # lamp",
            ),
        ] {
            assert_eq!(change_one(spot, change, at).unwrap(), expected);
        }
        let text = format!("{START}{spot}\n");
        let both = |change| change_all(&text, &[2, 3], change, Vec3::ZERO);
        let moved = both(Change::Move(Vec3::X)).unwrap();
        assert!(
            moved.ends_with(
                "spawn at 1 0 0 # start\nlight at 2 0 2.0 toward 2 1 0 radius 4 # lamp\n"
            )
        );
        let turned = both(turn(Vec3::Z, 90.0)).unwrap();
        assert!(turned.ends_with(
            "spawn at 0 0 0  facing 90 # start\nlight at 0 1 2.0 toward -1 1 0 radius 4 # lamp\n"
        ));
        let scaled = both(scale([2.0, 1.0, 1.0], Axes::Own)).unwrap();
        assert!(scaled.ends_with("light at 2 0 2.0 toward 2 1 0 radius 4 # lamp\n"));
        let why = both(turn(Vec3::X, 90.0)).unwrap_err();
        assert!(why.starts_with("The player start on line 2 can only turn around Z"));
    }

    #[test]
    fn entities_change_their_places_and_directions() {
        for (old, change, new) in [
            (
                "entity lamp  origin \"1  0 2.0\" name \"a b\" # c",
                turn(Vec3::Z, 90.0),
                "entity lamp  origin \"0  1 2.0\" name \"a b\"  way 90 # c",
            ),
            (
                "entity lamp way \"300\" speed 90 origin \"1 0 0\"",
                turn(Vec3::NEG_Z, -90.0),
                "entity lamp way 30 speed 90 origin \"0 1 0\"",
            ),
            (
                "entity gate max \"3 2 1\" min \"1 0 0\" exit \"5 0 0\"",
                turn(Vec3::Z, 90.0),
                "entity gate max \"0 3 1\" min \"-2 1 0\" exit \"0 5 0\"",
            ),
            (
                "entity gate max \"3 2 1\" min \"1 0 0\"",
                scale([2.0, 1.0, 0.5], Axes::World),
                "entity gate max \"6 2 0.5\" min \"2 0 0\"",
            ),
            (
                "entity unknown origin \"1 0 0\" move \"1 0 0\"",
                Change::Move(Vec3::Y),
                "entity unknown origin \"1 1 0\" move \"1 0 0\"",
            ),
            (
                "entity door origin \"1 0 0\" move \"0 1 0\"",
                turn(Vec3::X, 90.0),
                "entity door origin \"1 0 0\" move \"0 0 1\"",
            ),
        ] {
            assert_eq!(change_one(old, change, Vec3::ZERO).unwrap(), new);
        }
        let text = format!(
            "{START}box min 1 0 0 max 2 1 1 texture a entity gate\n\
             entity door name gate # d\nbox min 1 0 0 max 2 1 1 texture a\n"
        );
        let turned = change_all(&text, &[4], turn(Vec3::Z, 90.0), Vec3::ZERO).unwrap();
        let expected = text
            .replace(
                "min 1 0 0 max 2 1 1 texture a entity",
                "min -1 1 0 max 0 2 1 texture a entity",
            )
            .replace("gate # d", "gate  move \"0 1 2\" # d");
        assert_eq!(turned, expected);
        // Only a shape of the door.
        let moved = change_all(&text, &[3], Change::Move(Vec3::X), Vec3::ZERO).unwrap();
        let expected = text.replace(
            "min 1 0 0 max 2 1 1 texture a entity",
            "min 2 0 0 max 3 1 1 texture a entity",
        );
        assert_eq!(moved, expected);
    }

    #[test]
    fn a_direction_stays_in_the_range_of_its_property() {
        let turret = EntityType::new("turret", "")
            .property("aim", 10.0, "")
            .means(Meaning::Facing)
            .range(0.0, 360.0);
        let mut types = EntityTypes::default();
        types.register(turret).unwrap();
        for (line, expected) in [
            ("entity turret origin \"0 0 0\"", "aim 280"),
            ("entity turret origin \"0 0 0\" aim 90", "aim 0"),
            ("entity turret origin \"0 0 0\" aim 45", "aim 315"),
        ] {
            let text = format!("{START}{line}\n");
            let (map, lines) = (parse(&text), BTreeSet::from([3]));
            let right = turn(Vec3::Z, -90.0);
            let new = changed(&lines, (&map, &text), &types, &right, Vec3::ZERO).unwrap();
            assert!(new[&3].ends_with(expected), "{new:?}");
        }
    }

    #[test]
    fn many_small_turns_near_straight_up_add_up() {
        // Turning and rolling are almost the same there, and exactly at 90 degrees.
        for pitch in ["90", "-90", "89.99999", "89.999", "-89.9999999"] {
            let line = format!("box min 0 0 0 max 3 2 1 texture a turn 20 pitch {pitch} roll 7");
            let mut text = format!("{START}{line}\n");
            let mut exact = rotation(angles(&ShapeLine::new(&line).unwrap()).unwrap());
            for i in 0..300 {
                let axis = [Vec3::Z, Vec3::Y, Vec3::X, Vec3::NEG_Y][i % 4];
                let by = 0.01 + 0.37 * (i % 7) as f64;
                let around = Vec3::new(1.5, 1.0, 0.5);
                text = change_all(&text, &[3], turn(axis, by), around).unwrap();
                exact = DMat3::from_axis_angle(axis.as_dvec3(), by.to_radians()) * exact;
                let shape = ShapeLine::new(text.lines().nth(2).unwrap()).unwrap();
                let now = rotation(angles(&shape).unwrap());
                assert!(now.abs_diff_eq(exact, 1e-5), "{pitch}, turn {i}: {text}");
                let (min, max) = shape.corners().unwrap();
                assert!(
                    (max - min).abs_diff_eq(DVec3::new(3.0, 2.0, 1.0), 2e-5),
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn a_path_moves_turns_and_scales_with_its_bends() {
        let text = START.to_owned()
            + "path at at 0 0 0 at 8 0 1 radius 4 at 8 8.5 1 radius 4.5 at 0 8.5 1";
        let changed = |change| {
            let new = change_all(&text, &[3], change, Vec3::ZERO).unwrap();
            new.lines().nth(2).unwrap().to_owned()
        };
        assert_eq!(
            changed(Change::Move(Vec3::X)),
            "path at at 1 0 0 at 9 0 1 radius 4 at 9 8.5 1 radius 4.5 at 1 8.5 1"
        );
        assert_eq!(
            changed(turn(Vec3::Z, 90.0)),
            "path at at 0 0 0 at 0 8 1 radius 4 at -8.5 8 1 radius 4.5 at -8.5 0 1"
        );
        assert_eq!(
            changed(scale([2.0; 3], Axes::World)),
            "path at at 0 0 0 at 16 0 2 radius 8 at 16 17 2 radius 9 at 0 17 2"
        );
        // Both bends use up all of the way between them, and still fit after rounding.
        for degrees in 1..90 {
            changed(turn(Vec3::new(1.0, 2.0, 3.0), f64::from(degrees)));
        }
    }

    #[test]
    fn what_follows_a_path_only_moves_with_it() {
        let text = START.to_owned()
            + "path rails at 0 0 0 at 8 0 0\n\
               sweep rails min -1 0 max 1 1 texture a entity tram\n\
               repeat-model rails model lamp every 3 at 0 2 0\n\
               entity gate name tram\n";
        let change = |lines: &[usize], change| change_all(&text, lines, change, Vec3::ZERO);
        let moved = change(&[3, 4, 5], turn(Vec3::Z, 90.0)).unwrap();
        assert_eq!(
            moved,
            text.replace("at 0 0 0 at 8 0 0", "at 0 0 0 at 0 8 0")
        );
        for (lines, new, why) in [
            (
                &[4][..],
                Change::Move(Vec3::X),
                "Line 4 follows the path rails",
            ),
            (&[6], Change::Move(Vec3::X), "Line 4 follows the path rails"),
            (&[3, 5], turn(Vec3::X, 90.0), "The repeat-model on line 5"),
            (&[3, 4], scale([2.0; 3], Axes::World), "The sweep on line 4"),
        ] {
            let error = change(lines, new).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
        let map = map_text::parse(text.as_bytes()).unwrap();
        assert!(crate::alter::cut((&map, &text), 4, Vec3::X, Vec3::X, None).is_err());
        assert!(crate::alter::hollowed("sweep rails min -1 0 max 1 1 texture a", 0.1).is_err());
    }

    #[test]
    fn what_a_map_cannot_have_is_refused() {
        let tilt = turn(Vec3::X, 90.0);
        const BOX: &str = "box min 0 0 0 max 1 1 1 texture a";
        const TURNED_BOX: &str = "box min 0 0 0 max 1 1 1 texture a turn 45";
        for (line, change, why) in [
            (BOX, Change::Move(Vec3::X * 1000.0), "1000 m"),
            // Only its corners reach that far.
            (TURNED_BOX, Change::Move(Vec3::X * 999.0), "1000 m"),
            (BOX, Change::Move(Vec3::splat(f32::MAX)), "1000 m"),
            (BOX, Change::Move(Vec3::X * f32::NAN), "finite"),
            (BOX, turn(Vec3::Z, f64::INFINITY), "finite"),
            (BOX, turn(Vec3::ZERO, 90.0), "0 0 0"),
            (BOX, scale([1.0, 0.0, 1.0], Axes::Own), "above 0"),
            (BOX, scale([1.0, -1.0, 1.0], Axes::Own), "above 0"),
            (BOX, scale([1.0, 1.0, 0.005], Axes::Own), "1 cm"),
            (BOX, scale([f32::MAX; 3], Axes::Own), "1000 m"),
            (TURNED_BOX, scale([1.0, 2.0, 1.0], Axes::World), "is turned"),
            (
                "path a at 0 0 0 at 1 0 0",
                scale([1.0, 2.0, 1.0], Axes::World),
                "alike",
            ),
            (
                "hull at 0 0 0 at 1 0 0 at 0 1 0 at 0 0 1 texture a",
                scale([1.0, 1.0, 0.005], Axes::Own),
                "1 cm",
            ),
            (
                "water min 0 0 0 max 1 1 1 texture a",
                turn(Vec3::Z, 45.0),
                "90, 180 or 270",
            ),
            (
                "ladder min 0 0 0 max 1 1 1 facing 0",
                tilt,
                "90, 180 or 270",
            ),
            (
                "force min 0 0 0 max 1 1 1 push 1 0 0",
                turn(Vec3::Z, 45.0),
                "90, 180 or 270",
            ),
            (
                "entity gate min \"0 0 0\" max \"1 1 1\"",
                turn(Vec3::Z, 45.0),
                "The gate on line 3",
            ),
            ("entity lamp origin \"1 0 0\"", tilt, "faces"),
            ("entity relay name a", Change::Move(Vec3::X), "nothing"),
            (
                "light at 0 0 0 radius 900",
                scale([2.0; 3], Axes::Own),
                "radius",
            ),
            (
                "arch min 0 0 0 max 1 1 1 from 0 to 90 thickness 0.2 texture a",
                scale([0.3, 1.0, 1.0], Axes::Own),
                "walls",
            ),
            (
                "model a at 0 0 0 scale 60",
                scale([2.0; 3], Axes::Own),
                "from 0.01 to 100",
            ),
            ("model a at 0 0 0", Change::Move(Vec3::X * 1001.0), "1000 m"),
            ("ambient 1 2 3", Change::Move(Vec3::X), "Line 3 has nothing"),
        ] {
            let error = change_one(line, change, Vec3::ZERO).unwrap_err();
            assert!(error.contains(why), "{line}: {error}");
        }
        // Something thin that is there already can still move, and get wider.
        let poster = "box min 0 0 0 max 1 0.002 1 texture a";
        for change in [
            Change::Move(Vec3::X),
            scale([2.0, 1.0, 1.0], Axes::Own),
            tilt,
        ] {
            assert!(change_one(poster, change, Vec3::ZERO).is_ok());
        }
        // Far away, the numbers of a map are too coarse for it.
        let water = "water min 0 0 0 max 1 1 0.01 texture a";
        let results = (0..50).map(|i| {
            let by = Vec3::Z * (900.0 + 0.001 * i as f32);
            // What is not refused can be read, or this panics.
            change_one(water, Change::Move(by), Vec3::ZERO).is_ok()
        });
        let results: Vec<_> = results.collect();
        assert!(results.contains(&true) && results.contains(&false));
        let types = types();
        let map = parse(START);
        for line in [0, 1, 3, usize::MAX] {
            let lines = BTreeSet::from([line]);
            let change = Change::Move(Vec3::X);
            assert!(changed(&lines, (&map, START), &types, &change, Vec3::ZERO).is_err());
            assert_eq!(
                allowed(&lines, (&map, START), &types, Axes::Own),
                Allowed::default()
            );
            assert_eq!(middle((&map, START), &lines), None);
        }
    }

    #[test]
    fn handles_show_only_what_works() {
        let text = format!(
            "{START}box min 0 0 0 max 1 1 1 texture a turn 30\nwater min 0 0 0 max 1 1 1 texture a\n\
             light at 0 0 3 radius 1\nentity relay name a\nentity lamp origin \"0 0 0\"\n\
             model a at 0 0 0 turn 30\nsprite a at 0 0 0\nmark a at 0 0 0 facing 1 0 0\n"
        );
        let (map, types) = (parse(&text), types());
        const ALL: [bool; 3] = [true; 3];
        const NONE: [bool; 3] = [false; 3];
        const Z: [bool; 3] = [false, false, true];
        let allow = |moves, turns, only_quarters, scales, grows| Allowed {
            moves,
            turns,
            only_quarters,
            scales,
            grows,
        };
        for (lines, which, expected) in [
            (&[][..], Axes::Own, Allowed::default()),
            (&[2], Axes::Own, allow(true, Z, false, NONE, false)),
            (&[3], Axes::Own, allow(true, ALL, false, ALL, true)),
            (&[3], Axes::World, allow(true, ALL, false, Z, true)),
            (&[4], Axes::Own, allow(true, Z, true, ALL, true)),
            (&[5], Axes::Own, allow(true, NONE, false, NONE, true)),
            (&[6], Axes::Own, Allowed::default()),
            (&[7], Axes::Own, allow(true, Z, false, NONE, false)),
            (&[8], Axes::Own, allow(true, ALL, false, NONE, true)),
            (&[9], Axes::Own, allow(true, NONE, false, Z, true)),
            (&[10], Axes::Own, allow(true, ALL, false, NONE, true)),
            (&[3, 8], Axes::Own, allow(true, ALL, false, NONE, true)),
            (&[2, 5], Axes::Own, allow(true, Z, false, ALL, true)),
            (&[3, 4], Axes::Own, allow(true, Z, true, Z, true)),
        ] {
            let set = lines.iter().copied().collect();
            assert_eq!(
                allowed(&set, (&map, &text), &types, which),
                expected,
                "{lines:?}"
            );
        }
        let own = axes(&BTreeSet::from([3]), &text, Axes::Own);
        assert!(own[0].abs_diff_eq(Vec3::new(0.75f32.sqrt(), 0.5, 0.0), 1e-6));
        assert_eq!(axes(&BTreeSet::from([3, 4]), &text, Axes::Own), Vec3::AXES);
    }
}
