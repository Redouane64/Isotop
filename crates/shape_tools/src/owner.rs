// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Gives shapes to an entity, such as a door, or back to the world.

use crate::group::{self, bounds, parts};
use crate::line::{ShapeLine, number, quoted};
use editor_api::new_name;
use glam::Vec3;
use map_api::{Entity, Map};
use std::collections::{BTreeMap, HashMap};
use world::{EntityType, EntityTypes, Value};

/// Something lower than this, in metres, is no door that opens by its own height.
const LOWEST_DOOR: f32 = 1.0;

/// Who gets shapes.
pub enum Owner<'a> {
    /// A new entity of this type.
    New(&'a EntityType),
    /// The entity with this name.
    Old(&'a str),
    World,
}

/// The names of the entities that these shapes belong to, each once. It is None for
/// shapes of the world.
pub fn owners<'a>(map: &'a Map, shapes: &BTreeMap<usize, &str>) -> Vec<Option<&'a str>> {
    let owners = by_line(map);
    let mut found: Vec<_> = shapes.keys().map(|l| owners.get(l).copied()).collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// The name of the entity on each line of a shape that has one.
fn by_line(map: &Map) -> HashMap<usize, &str> {
    let shapes = parts(map).filter_map(|(line, entity)| Some((line?, name_of(entity))));
    shapes.collect()
}

fn name_of(entity: &Entity) -> &str {
    group::name_of(&entity.properties).unwrap_or_default()
}

/// What takes the place of lines, by their numbers.
pub type NewLines = BTreeMap<usize, Vec<String>>;

/// What the lines of the shapes say afterwards, and what takes the place of each line that
/// changes. An entity that needs
/// shapes and loses its last one is removed, unless a light, a mark or a force still names it. A new one can get
/// a `name`.
pub fn moved_to(
    (map, types): (&Map, &EntityTypes),
    shapes: &BTreeMap<usize, &str>,
    to: &Owner,
    name: Option<&str>,
) -> Option<(Vec<String>, NewLines)> {
    let new = match to {
        Owner::New(entity_type) => {
            let name = name.map(String::from);
            Some(name.unwrap_or_else(|| new_name(entity_type.name(), map)))
        }
        Owner::Old(name) => Some((*name).to_owned()),
        Owner::World => None,
    };
    let mut entity = match to {
        Owner::New(entity_type) => {
            let lines = shapes.keys().copied().collect();
            let (min, max) = bounds(map, &lines)?;
            Some(entity_line(entity_type, new.as_deref()?, min, max))
        }
        _ => None,
    };
    let owners = by_line(map);
    let (mut lines, mut edits) = (Vec::new(), NewLines::new());
    for (line, text) in shapes {
        if owners.get(line).copied() == new.as_deref() {
            lines.push((*text).to_owned());
            continue;
        }
        let text = ShapeLine::new(text)?.with_owner(new.as_deref());
        let insert = entity.take().into_iter().chain([text.clone()]).collect();
        edits.insert(*line, insert);
        lines.push(text);
    }
    for (i, mover) in map.movers.iter().enumerate() {
        let entity = &map.entities[mover.entity];
        let left = mover.brushes.iter().map(|brush| brush.line);
        let lights = map.lights.iter();
        let lights = lights.filter(|light| light.entity == Some(mover.entity));
        let left = left.chain(lights.map(|light| light.line));
        let volumes = map.volumes.iter();
        let volumes = volumes.filter(|v| v.mover == Some(i));
        let left = left.chain(volumes.map(|volume| volume.line));
        let left = left.chain(map.models_of(i).map(|m| m.line));
        let mut left = left.chain(map.marks_of(i).map(|m| m.line)).flatten();
        let is_empty = left.all(|line| shapes.contains_key(&line));
        let entity_type = types.get(&entity.type_name);
        if is_empty
            && new.as_deref() != Some(name_of(entity))
            && !map.volumes.iter().any(|v| v.switch == Some(mover.entity))
            && entity_type.is_some_and(EntityType::does_need_shapes)
            && let Some(line) = entity.line
        {
            edits.insert(line, Vec::new());
        }
    }
    Some((lines, edits))
}

/// Whatever has a way to go, such as a door, goes up by its own height. Something flat,
/// such as a lift, keeps the way of its type.
///
/// What swings on a hinge gets it at its edge, where people can take hold of it. Something
/// small and upright, such as a lever, tips over instead. What turns around its center
/// does so like a wheel, around its thinnest side.
fn entity_line(entity_type: &EntityType, name: &str, min: Vec3, max: Vec3) -> String {
    let line = format!("entity {}  name {}", entity_type.name(), quoted(name));
    let size = max - min;
    let has = |name: &str| {
        let mut properties = entity_type.properties().iter();
        properties.any(|p| p.name == name && matches!(p.default, Value::Vector(_)))
    };
    let write = |name: &str, value: Vec3| {
        let [x, y, z] = value.to_array().map(|n| number(tidy(n)));
        format!("  {name} \"{x} {y} {z}\"")
    };
    let is_high = size.z >= LOWEST_DOOR;
    if has("move") && is_high {
        return line + &write("move", Vec3::Z * size.z);
    }
    if has("hinge") {
        let middle = (min + max) / 2.0;
        let foot = middle.with_z(min.z);
        let is_lever = !is_high && size.z > size.x.max(size.y);
        return match (is_lever, size.x >= size.y) {
            (true, true) => line + &write("hinge", foot) + &write("axis", Vec3::Y),
            (true, false) => line + &write("hinge", foot) + &write("axis", Vec3::X),
            (false, true) => line + &write("hinge", foot.with_x(min.x)),
            (false, false) => line + &write("hinge", foot.with_y(min.y)),
        };
    }
    let thinnest = Vec3::AXES[size.min_position()];
    if has("center") && has("axis") && thinnest != Vec3::Z {
        return line + &write("axis", thinnest);
    }
    line
}

/// Without what rounding added.
fn tidy(number: f32) -> f64 {
    (f64::from(number) * 1e4).round() / 1e4
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "isotope-map 1\nspawn at 1 1 0\n\
        box min 0 0 0 max 1 0.2 2.4 texture a # left\n\
        \thull at 0 0 0 at 1 0 0 entity \"big hall\"  at 0 1 0 at 0 0 1 texture a# right\n\
        entity door name \"big hall\" # main\n\
        box min 3 0 0 max 4 0.2 2 texture entity entity \"big hall\"\n\
        entity door name door-1\nentity zone name area\n\
        box min 5 0 0 max 6 1 0.2 texture a entity area\n";

    fn types() -> EntityTypes {
        let mut types = EntityTypes::default();
        let door = EntityType::new("door", "").property("move", Vec3::Z, "");
        let lever = EntityType::new("lever", "").property("hinge", Vec3::ZERO, "");
        let wheel = EntityType::new("wheel", "").property("center", Vec3::ZERO, "");
        let wheel = wheel.property("axis", Vec3::Z, "");
        for new in [
            door.needs_shapes(),
            EntityType::new("zone", ""),
            lever,
            wheel,
        ] {
            types.register(new).unwrap();
        }
        types
    }

    /// The map after shapes on these lines got another owner.
    fn give(text: &str, lines: &[usize], to: impl Fn(&EntityTypes) -> Owner<'_>) -> String {
        let (map, types) = (map_text::parse(text.as_bytes()).unwrap(), types());
        let mut all: Vec<String> = text.lines().map(String::from).collect();
        let shapes = lines.iter().map(|line| (*line, text.lines().nth(line - 1)));
        let shapes = shapes.map(|(line, text)| (line, text.unwrap())).collect();
        let (new, edits) = moved_to((&map, &types), &shapes, &to(&types), None).unwrap();
        for (line, insert) in edits.into_iter().rev() {
            all.splice(line - 1..line, insert);
        }
        let after = all.join("\n") + "\n";
        map_text::parse(after.as_bytes()).unwrap();
        assert!(new.iter().all(|line| all.contains(line)), "{new:?}");
        after
    }

    fn door(types: &EntityTypes) -> Owner<'_> {
        Owner::New(types.get("door").unwrap())
    }

    #[test]
    fn a_new_door_opens_by_its_height_and_its_name_is_free() {
        let new = "entity door  name door-2  move \"0 0 2.4\"\n\
            box min 0 0 0 max 1 0.2 2.4 texture a  entity door-2 # left\n";
        let old = "box min 0 0 0 max 1 0.2 2.4 texture a # left\n";
        assert_eq!(give(MAP, &[3], door), MAP.replace(old, new));
        // Something flat keeps the default. Its zone needs no shapes, so it stays.
        let flat = "box min 5 0 0 max 6 1 0.2 texture a entity ";
        let expected = MAP.replace(
            &format!("{flat}area"),
            &format!("entity door  name door-2\n{flat}door-2"),
        );
        assert_eq!(give(MAP, &[9], door), expected);
    }

    #[test]
    fn what_turns_gets_a_hinge_or_an_axis_that_fits_its_shape() {
        for (kind, size, expected) in [
            ("lever", "1.2 0.1 2.1", "  hinge \"0 0.05 0\""),
            ("lever", "0.1 1.2 2.1", "  hinge \"0.05 0 0\""),
            ("lever", "0.8 0.1 0.1", "  hinge \"0 0.05 0\""),
            (
                "lever",
                "0.2 0.1 0.6",
                "  hinge \"0.1 0.05 0\"  axis \"0 1 0\"",
            ),
            (
                "lever",
                "0.1 0.2 0.6",
                "  hinge \"0.05 0.1 0\"  axis \"1 0 0\"",
            ),
            ("wheel", "1 0.1 1", "  axis \"0 1 0\""),
            ("wheel", "0.1 1 1", "  axis \"1 0 0\""),
            ("wheel", "1 1 0.1", ""),
        ] {
            let shape = format!("box min 0 0 0 max {size} texture a");
            let map = format!("isotope-map 1\nspawn at 1 1 0\n{shape}\n");
            let new = give(&map, &[3], |types| Owner::New(types.get(kind).unwrap()));
            let line = format!("entity {kind}  name {kind}-1{expected}\n");
            assert!(new.contains(&line), "{new}");
        }
    }

    #[test]
    fn shapes_go_back_to_the_world() {
        let one = MAP.replace(" entity \"big hall\"  at", "  at");
        assert_eq!(give(MAP, &[3, 4], |_| Owner::World), one);
        // The last one takes the door away.
        let both = one
            .replace(" texture entity entity \"big hall\"", " texture entity")
            .replace("entity door name \"big hall\" # main\n", "");
        assert_eq!(give(MAP, &[4, 6], |_| Owner::World), both);
        let zone = MAP.replace(" texture a entity area", " texture a");
        assert_eq!(give(MAP, &[9], |_| Owner::World), zone);
    }

    #[test]
    fn an_entity_that_still_switches_a_light_stays() {
        let light = "light at 0 0 2 radius 3 entity door-1\n";
        let map = MAP.to_owned() + "box min 7 0 0 max 8 1 2 texture a entity door-1\n" + light;
        let freed = map.replace("texture a entity door-1", "texture a");
        assert_eq!(give(&map, &[10], |_| Owner::World), freed);
        let bare = freed.replace(" entity door-1", "");
        let bare = bare.replace("entity door name door-1\n", "");
        assert_eq!(give(&map, &[10, 11], |_| Owner::World), bare);
    }

    #[test]
    fn an_entity_that_still_switches_a_force_stays() {
        let map = MAP.to_owned()
            + "box min 7 0 0 max 8 1 2 texture a entity door-1\n\
               force min 7 0 2 max 8 1 4 push 0 0 9 entity door-1 switch door-1\n";
        let bare = map.replace(" texture a entity door-1", " texture a");
        let bare = bare.replace("9 entity door-1", "9");
        assert_eq!(give(&map, &[10, 11], |_| Owner::World), bare);
    }

    #[test]
    fn shapes_are_added_to_an_entity() {
        fn hall(_: &EntityTypes) -> Owner<'_> {
            Owner::Old("big hall")
        }
        let added = MAP.replace("a # left", "a  entity \"big hall\" # left");
        assert_eq!(give(MAP, &[3, 4], hall), added);
        // Those of another door, which is empty then.
        let other = MAP.replace("a # left", "a entity door-1 # left");
        let moved = added
            .replace("a  entity", "a entity")
            .replace("entity door name door-1\n", "");
        assert_eq!(give(&other, &[3, 6], hall), moved);
    }
}
