// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Puts what follows a path on it: a train with its shapes, or the place where one stops.
//! What an entity is called doesn't matter. It needs a property that names a path, and for
//! the rest the names that `docs/maps.md` gives them: `axles` and `faces`.

use crate::aim::brushes;
use crate::change::{Change, changed, with_shapes};
use crate::group::{bounds, parts};
use crate::line::{ShapeLine, number, tidy};
use crate::owner::{NewLines, Owner, moved_to};
use glam::{Mat3, Quat, Vec2, Vec3};
use map_api::{Brush, Entity, Map, NamedPath, PlacedModel};
use physics_api::{Faces, Follow};
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{FRAC_PI_2, PI};
use world::{EntityType, EntityTypes, Meaning, Property, Role, Value};

/// What lies along a path and is higher than this above it, in metres, is a wall or a roof,
/// and nothing that something stands on.
const HIGHEST: f64 = 0.5;
/// How steep the lower side of something can be, as the height of its normal.
const LOWER_SIDE: f32 = -0.7;
/// Directions that are closer are the same, in radians.
const SAME: f32 = 1e-3;
/// Something that is longer than wide by less than this share has no long side.
const SQUARE: f32 = 0.05;

/// The first type that follows a path with its shapes, such as a train.
pub fn rider(types: &EntityTypes) -> Option<&EntityType> {
    let mut types = types.iter().filter(|known| known.does_need_shapes());
    types.find(|known| path_property(known).is_some())
}

/// The property of a type that says which path it follows.
pub fn path_property(known: &EntityType) -> Option<&Property> {
    let mut properties = known.properties().iter();
    properties.find(|property| {
        property.role == Role::Setting && property.allows.meaning == Some(Meaning::Path)
    })
}

/// How something rides.
struct Way {
    axles: f32,
    faces: Faces,
}

impl Way {
    fn new(known: &EntityType, entity: Option<&Entity>) -> Self {
        let value = |name: &str| -> Option<Value> {
            let property = known.properties().iter().find(|p| p.name == name)?;
            let mut written = entity.into_iter().flat_map(|entity| &entity.properties);
            let written = written.find(|(other, _)| other == name);
            let value = written.and_then(|(_, text)| property.value(text).ok());
            Some(value.unwrap_or_else(|| property.default.clone()))
        };
        let axles = match value("axles") {
            Some(Value::Number(axles)) => axles as f32,
            _ => 0.0,
        };
        let faces = match value("faces") {
            Some(Value::Text(name)) => Faces::named(&name),
            _ => None,
        };
        Self {
            axles,
            faces: faces.unwrap_or_default(),
        }
    }
}

/// What lines say once the entities on them, or those that own them, stand on a path. Their
/// shapes go to the nearest place on it and turn along it, as little as possible, so that
/// the same end stays in front. An entity without shapes, such as a stop, only gets the
/// place. `height` is how far above the path their lower side is, in metres. Without it, they
/// stand on what lies along the path, such as rails.
pub fn put_on_path(
    lines: &BTreeSet<usize>,
    (map, text): (&Map, &str),
    path: &str,
    height: Option<f32>,
    types: &EntityTypes,
) -> Result<BTreeMap<usize, String>, String> {
    let named = find(map, path)?;
    if height.is_some_and(|height| !height.is_finite()) {
        return Err("The height must be a finite number.".into());
    }
    let owners = parts(map).filter(|(line, _)| line.is_some_and(|line| lines.contains(&line)));
    let owners: BTreeSet<usize> = owners.filter_map(|(_, entity)| entity.line).collect();
    let chosen = |entity: &&Entity| {
        let line = entity.line;
        line.is_some_and(|line| lines.contains(&line) || owners.contains(&line))
    };
    let mut new = BTreeMap::new();
    for entity in map.entities.iter().filter(chosen) {
        let Some(line) = entity.line else { continue };
        let type_name = &entity.type_name;
        let known = types.get(type_name);
        let property = known.and_then(|known| Some((known, path_property(known)?)));
        let (known, property) = property
            .ok_or_else(|| format!("The {type_name} on line {line} can't follow a path."))?;
        let own = with_shapes(map, &BTreeSet::from([line]));
        if own.len() > 1 {
            let way = Way::new(known, Some(entity));
            new.extend(standing(&own, (map, text), named, height, &way, types)?);
        }
        let old = text.lines().nth(line - 1).unwrap_or_default();
        let mut now = new.remove(&line).unwrap_or_else(|| old.to_owned());
        now = with_property(&now, entity, &property.name, path)?;
        if own.len() == 1 {
            now = with_place(&now, entity, known, named)?;
        }
        if now != old {
            new.insert(line, now);
        }
    }
    if map.entities.iter().any(|entity| chosen(&entity)) {
        return Ok(new);
    }
    Err("Only entities can follow a path. Make one of these shapes first, such as a train.".into())
}

/// The same for shapes of the world, which become a new entity: what they say then, and the
/// lines in their place.
pub fn made_on_path(
    shapes: &BTreeMap<usize, &str>,
    (map, text): (&Map, &str),
    path: &str,
    types: &EntityTypes,
) -> Result<(Vec<String>, NewLines), String> {
    let named = find(map, path)?;
    let known = rider(types).ok_or("No type of entity follows a path with its shapes.")?;
    let property = path_property(known).ok_or("This type follows no path.")?;
    let lines = shapes.keys().copied().collect();
    let way = Way::new(known, None);
    let moved = standing(&lines, (map, text), named, None, &way, types)?;
    let shapes: BTreeMap<usize, &str> = shapes
        .iter()
        .map(|(line, old)| (*line, moved.get(line).map_or(*old, String::as_str)))
        .collect();
    let new = moved_to((map, types), &shapes, &Owner::New(known), None);
    let (texts, mut new) = new.ok_or("These shapes can't be read.")?;
    // The new entity comes before the first shape.
    let first = new.values_mut().find_map(|lines| lines.first_mut());
    if let Some(entity) = first {
        let shape = ShapeLine::new(entity).ok_or("These shapes can't be read.")?;
        *entity = shape.replaced(vec![shape.with_new(&property.name, path)]);
    }
    Ok((texts, new))
}

fn find<'a>(map: &'a Map, path: &str) -> Result<&'a NamedPath, String> {
    let found = map.paths.iter().find(|named| named.name == path);
    found.ok_or_else(|| {
        let names: Vec<&str> = map.paths.iter().map(|named| named.name.as_str()).collect();
        match names.is_empty() {
            true => format!("No path is called {path:?}, and the map has none. Add one first."),
            false => format!(
                "No path is called {path:?}. The map has {}.",
                names.join(", ")
            ),
        }
    })
}

fn with_property(text: &str, entity: &Entity, name: &str, value: &str) -> Result<String, String> {
    let shape = ShapeLine::new(text).ok_or("This line can't be read.")?;
    let written = entity
        .properties
        .iter()
        .rposition(|(other, _)| other == name);
    Ok(match written {
        Some(i) => shape.with_values(vec![(i, value.into())]),
        None => shape.replaced(vec![shape.with_new(name, value)]),
    })
}

/// Puts the place that an entity names on the path.
fn with_place(
    text: &str,
    entity: &Entity,
    known: &EntityType,
    named: &NamedPath,
) -> Result<String, String> {
    let mut properties = known.properties().iter();
    let is_place = |p: &&Property| p.allows.meaning == Some(Meaning::Place);
    let Some(property) = properties.find(is_place) else {
        return Err(format!(
            "A {} needs shapes before it can be on a path.",
            known.name()
        ));
    };
    let mut written = entity.properties.iter().rev();
    let written = written.find(|(name, _)| *name == property.name);
    let written = written.and_then(|(_, text)| world::parse_vector(text));
    let at = written.unwrap_or_default();
    let place = named.path.at(named.path.nearest(at)).place;
    let place = tidy(place).to_array().map(number).join(" ");
    with_property(text, entity, &property.name, &place)
}

/// What these lines say once their shapes stand on the path together.
fn standing(
    lines: &BTreeSet<usize>,
    (map, text): (&Map, &str),
    named: &NamedPath,
    height: Option<f32>,
    way: &Way,
    types: &EntityTypes,
) -> Result<BTreeMap<usize, String>, String> {
    let path = &named.path;
    let (min, max) = bounds(map, lines).ok_or("These shapes have no place.")?;
    let lowest = ((min + max) / 2.0).with_z(min.z);
    let solids = solids(map, lines);
    let own = Own::new(&solids, path.at(path.nearest(lowest)).direction);
    let is_turned = way.faces != Faces::Nowhere && !solids.is_empty();
    let foot = if is_turned { own.foot } else { lowest };
    let near = path.nearest(foot);
    let near = match path.room(way.axles.into()) {
        Some((first, last)) => near.clamp(first, last),
        None => near,
    };
    let follow = Follow {
        path: 0,
        home: near,
        home_path: 0,
        from: near,
        to: near,
        start: 0,
        enter: 0.0,
        speed: 0.0,
        gain: 0.0,
        axles: way.axles,
        faces: way.faces,
    };
    let (place, turn) = follow.touch(near, path);
    let by = match is_turned {
        true => (turn * Quat::from_mat3(&own.axes).inverse()).normalize(),
        false => Quat::IDENTITY,
    };
    let height = height.unwrap_or_else(|| top(map, text, named, own.half));
    let to = place + turn * Vec3::Z * height;
    let (axis, angle) = by.to_axis_angle();
    // Without what rounding left, so that numbers stay easy to read.
    let axis = match axis.z.abs() > 1.0 - 1e-6 {
        true => Vec3::Z * axis.z.signum(),
        false => axis,
    };
    let angle = if angle > PI { angle - 2.0 * PI } else { angle };
    let degrees = (f64::from(angle).to_degrees() * 1e4).round() / 1e4;
    let change = Change::Place {
        axis,
        degrees,
        by: tidy(to - foot).as_vec3(),
    };
    changed(lines, (map, text), types, &change, foot)
}

/// How high what lies along a path is, as far as something this wide to each side of its
/// middle can stand on it.
fn top(map: &Map, text: &str, named: &NamedPath, half: f32) -> f32 {
    let texts: Vec<&str> = text.lines().collect();
    let followers = map.followers.iter();
    let followers = followers.filter(|follower| map.paths[follower.path].name == named.name);
    let tops = followers.filter_map(|follower| {
        let text = texts.get(follower.line?.checked_sub(1)?)?;
        ShapeLine::new(text)?.top_on_path(half.into())
    });
    tops.filter(|top| (0.0..=HIGHEST).contains(top))
        .fold(0.0, f64::max) as f32
}

/// All shapes of these lines. A model counts as the box around it, turned with it.
fn solids(map: &Map, lines: &BTreeSet<usize>) -> Vec<Brush> {
    let is_on = |line: Option<usize>| line.is_some_and(|line| lines.contains(&line));
    let models = map.models.iter().filter(|model| is_on(model.line));
    let models = models.filter_map(PlacedModel::around);
    let shapes = brushes(map).filter(|brush| is_on(brush.line)).cloned();
    shapes.chain(models).collect()
}

/// How some shapes stand now.
struct Own {
    /// To their front, their left and their top.
    axes: Mat3,
    /// The middle of their lower side.
    foot: Vec3,
    /// Half of how wide they are.
    half: f32,
}

impl Own {
    /// Which end is in front can't be seen, so it is the one that is closer to `ahead`.
    fn new(solids: &[Brush], ahead: Vec3) -> Self {
        let faces = || solids.iter().flat_map(|solid| solid.faces());
        let area = |corners: &[Vec3]| {
            let pairs = corners[1..].windows(2);
            let sum = pairs.map(|pair| (pair[0] - corners[0]).cross(pair[1] - corners[0]));
            sum.sum::<Vec3>().length() / 2.0
        };
        let lower = faces().filter(|face| face.plane.normal.z < LOWER_SIDE);
        let lower = lower.max_by(|a, b| area(a.corners()).total_cmp(&area(b.corners())));
        let up = lower.map_or(Vec3::Z, |face| -face.plane.normal);
        // Only what is turned can lean.
        let up = if up.z > 1.0 - 1e-6 { Vec3::Z } else { up };
        let level = Quat::from_rotation_arc(Vec3::Z, up);
        let flat = |p: Vec3| level.inverse() * p;
        let corners: Vec<Vec3> = faces()
            .flat_map(|f| f.corners())
            .map(|p| flat(*p))
            .collect();

        // The smallest box around them has a side along one of theirs.
        let sides = faces().flat_map(|face| {
            let corners = face.corners();
            let next = corners.iter().cycle().skip(1);
            corners
                .iter()
                .zip(next)
                .map(|(a, b)| flat(*b - *a).truncate())
        });
        let angles = sides.filter(|side| side.length_squared() > 1e-6);
        let angles = angles.map(|side| (side.to_angle().rem_euclid(FRAC_PI_2) / SAME).round());
        let angles: BTreeSet<u16> = angles.map(|angle| angle as u16).collect();
        let sized = |angle: f32| {
            let along = Vec2::from_angle(angle);
            let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
            for p in &corners {
                let p = Vec2::new(p.truncate().dot(along), p.truncate().dot(along.perp()));
                (low, high) = (low.min(p), high.max(p));
            }
            (angle, low, high)
        };
        let boxes = angles
            .into_iter()
            .map(|angle| sized(f32::from(angle) * SAME));
        let smallest = boxes.reduce(|a, b| {
            let area = |(_, low, high): &(f32, Vec2, Vec2)| (*high - *low).element_product();
            if area(&b) < area(&a) * 0.999 { b } else { a }
        });
        let (angle, low, high) = smallest.unwrap_or((0.0, Vec2::ZERO, Vec2::ZERO));
        let bottom = corners
            .iter()
            .map(|p| p.z)
            .reduce(f32::min)
            .unwrap_or_default();
        let along = Vec2::from_angle(angle);
        let (size, middle) = (high - low, (low + high) / 2.0);
        let foot = along * middle.x + along.perp() * middle.y;

        let long = |side: f32, other: f32| side >= other * (1.0 - SQUARE);
        let mut ways = Vec::new();
        for (side, other, way) in [(size.x, size.y, along), (size.y, size.x, along.perp())] {
            if long(side, other) {
                ways.extend([(way, other), (-way, other)]);
            }
        }
        let ways = ways
            .into_iter()
            .map(|(way, width)| (level * way.extend(0.0), width));
        let best = ways.max_by(|(a, _), (b, _)| a.dot(ahead).total_cmp(&b.dot(ahead)));
        let (front, width) = best.unwrap_or((level * Vec3::X, 0.0));
        Self {
            axes: Mat3::from_cols(front, up.cross(front), up),
            foot: level * foot.extend(bottom),
            half: width / 2.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::renamed_path;

    const START: &str = "isotope-map 1\nspawn at 0 0 0\n";
    const RAILS: &str = "sweep rails  min -0.8 0.1  max -0.7 0.2  texture metal\n\
        sweep rails  min 2 0  max 2.2 0.4  texture metal\n";

    fn types() -> EntityTypes {
        let mut registry = modules::Registry::default();
        let module = mechanisms::MechanismsModule;
        modules::Module::register(&module, &mut registry).unwrap();
        registry.take().unwrap()
    }

    fn parse(text: &str) -> Map {
        map_text::parse(text.as_bytes()).unwrap_or_else(|error| panic!("{error}\n{text}"))
    }

    fn with(text: &str, new: &BTreeMap<usize, String>) -> String {
        let lines = text.lines().enumerate();
        let lines = lines.map(|(i, old)| new.get(&(i + 1)).map_or(old, String::as_str));
        lines.map(|line| format!("{line}\n")).collect()
    }

    fn put(text: &str, line: usize, height: Option<f32>) -> Result<String, String> {
        let map = parse(text);
        let lines = BTreeSet::from([line]);
        let new = put_on_path(&lines, (&map, text), "rails", height, &types())?;
        Ok(with(text, &new))
    }

    #[test]
    fn a_train_turns_along_its_path_and_stands_on_the_rails() {
        let map = format!(
            "{START}path rails at 10 0 0 at 10 50 0\n{RAILS}entity train  name tram\n\
             box min 0 20 3  max 6 22 5  texture a  entity tram\n"
        );
        let expected = |low: &str, high: &str| {
            format!(
                "{START}path rails at 10 0 0 at 10 50 0\n{RAILS}entity train  name tram  path rails\n\
                 box min 9 18 {low}  max 11 24 {high}  texture a  entity tram\n"
            )
        };
        // The rail that is beside it doesn't lift it.
        assert_eq!(put(&map, 7, None), Ok(expected("0.2", "2.2")));
        assert_eq!(put(&map, 6, Some(1.0)), Ok(expected("1", "3")));
    }

    #[test]
    fn a_train_leans_on_a_hill_and_stays_as_it_is_the_second_time() {
        let map = format!(
            "{START}path rails at 0 0 0 at 30 40 10\nentity train  name tram  FACES\n\
             box min 12 20 3  max 18 22 5  texture a  entity tram\n\
             wedge min 18 20 3  max 19 22 5  texture a  rises -x  entity tram\n"
        );
        let direction = Vec3::new(30.0, 40.0, 10.0).normalize();
        let level = direction.with_z(0.0).normalize();
        for (faces, front) in [("", direction), ("faces sides", level)] {
            let after = put(&map.replace("FACES", faces), 4, None).unwrap();
            let moved = parse(&after);
            let solids: Vec<Brush> = moved.movers[0].brushes.clone();
            let own = Own::new(&solids, direction);
            assert!(own.axes.x_axis.distance(front) < 1e-3, "{after}");
            let path = &moved.paths[0].path;
            let on_path = path.at(path.nearest(own.foot)).place;
            assert!(
                own.foot.distance(on_path) < 1e-2,
                "{} {on_path} {after}",
                own.foot
            );
            // The nose still is in front.
            let nose = moved.movers[0].brushes[1].bounds();
            assert!(
                nose.1.x > moved.movers[0].brushes[0].bounds().1.x,
                "{after}"
            );
            let again = parse(&put(&after, 4, None).unwrap());
            for (a, b) in moved.movers[0].brushes.iter().zip(&again.movers[0].brushes) {
                let ((a, b), (c, d)) = (a.bounds(), b.bounds());
                assert!(a.distance(c) < 0.01 && b.distance(d) < 0.01, "{after}");
            }
        }
    }

    #[test]
    fn a_stop_gets_the_nearest_place_and_shapes_become_a_train() {
        let map = format!(
            "{START}path rails at 0 0 0.5 at 30 0 0.5\nentity stop  at \"12 4 0\"  wait 5\n\
             box min 5 3 0  max 9 5 2  texture a\n"
        );
        let stop = put(&map, 4, None).unwrap();
        let line = "entity stop  at \"12 0 0.5\"  wait 5  path rails";
        assert_eq!(stop.lines().nth(3), Some(line));

        let parsed = parse(&map);
        let shapes = BTreeMap::from([(5, map.lines().nth(4).unwrap())]);
        let (_, new) = made_on_path(&shapes, (&parsed, &map), "rails", &types()).unwrap();
        let expected = [
            "entity train  name train-1  path rails",
            "box min 5 -1 0.5  max 9 1 2.5  texture a  entity train-1",
        ];
        assert_eq!(new[&5], expected);
    }

    #[test]
    fn what_can_not_follow_a_path_is_refused_with_a_reason() {
        let map = format!(
            "{START}path metro at 0 0 0 at 9 0 0\nentity door  name a\n\
             box min 0 0 0 max 1 1 1 texture a entity a\nbox min 0 0 0 max 1 1 1 texture a\n\
             entity train  name b"
        );
        let parsed = parse(&map);
        let refused = |path: &str, line: usize| {
            let lines = BTreeSet::from([line]);
            put_on_path(&lines, (&parsed, &map), path, None, &types()).unwrap_err()
        };
        assert!(refused("rails", 4).contains("The map has metro"));
        assert!(refused("metro", 5).contains("door on line 4 can't follow"));
        assert!(refused("metro", 6).contains("Only entities"));
        assert!(refused("metro", 7).contains("needs shapes"));
    }

    #[test]
    fn trains_and_stops_follow_a_path_that_gets_another_name() {
        let map = format!(
            "{START}path rails at 0 0 0 at 9 0 0\nentity train  name rails  path rails\n\
             entity stop  path \"rails\"\nentity stop  path other\n\
             sweep rails min 0 0 max 1 1 texture a\n"
        );
        let new = renamed_path((&parse(&map), &map), 3, "metro", &types()).unwrap();
        let expected = map
            .replace("path rails", "path metro")
            .replace("path \"rails\"", "path metro")
            .replace("sweep rails", "sweep metro");
        assert_eq!(with(&map, &new), expected);
    }
}
