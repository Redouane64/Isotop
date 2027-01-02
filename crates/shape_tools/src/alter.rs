// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the tools do with lines of a map, without a window, for commands. `change` moves,
//! turns and scales.

use crate::change::{Axes, Change, axes, single};
use crate::group::{
    Kind, Names, bounds, copies_with, kind, members, name_of, parts, switched, with_paths,
};
use crate::line::{ShapeLine, tidy, without_comment};
use crate::path::with_followers;
use crate::solid::{Plane, Solid};
use crate::split::{self, Cut};
use glam::Vec3;
use map_api::{Entity, Map, PlacedModel};
use std::collections::{BTreeMap, BTreeSet};
use world::{EntityTypes, Property, Role, Value};

pub use crate::change::with_shapes;
pub use crate::owner::{Owner, moved_to};

/// What stays where it is on one axis while something gets another size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keep {
    /// The side with the lower number.
    Low,
    #[default]
    Middle,
    High,
}

/// The scale that gives things another size on some axes, in metres, and the point around
/// which it does. `new` gets an axis and the present size there. None leaves that as it is.
pub fn resizing(
    lines: &BTreeSet<usize>,
    (map, text): (&Map, &str),
    along: Axes,
    keep: [Keep; 3],
    new: impl Fn(usize, f32) -> Option<f32>,
) -> Result<(Change, Vec3), String> {
    let all = with_shapes(map, lines);
    let shape = single(&all, text).and_then(ShapeLine::new);
    let own = shape.filter(|_| along == Axes::Own);
    let own = own.and_then(|shape| shape.corners());
    let own = own.map(|(min, max)| (min.as_vec3(), max.as_vec3()));
    let mut models = map.models.iter();
    let model = models.find(|model| model.line.as_ref() == all.first());
    let model = model.filter(|_| all.len() == 1 && along == Axes::Own);
    let own = own.or_else(|| turned_box(model?));
    let (min, max) = own
        .or_else(|| bounds(map, &all))
        .ok_or("This has no size.")?;
    let (size, ways) = (max - min, axes(&all, text, along));
    let (mut by, mut around) = (Vec3::ONE, (min + max) / 2.0);
    for axis in 0..3 {
        let old = size[axis];
        let Some(new) = new(axis, old) else {
            continue;
        };
        let name = ["x", "y", "z"][axis];
        if old <= 0.0 {
            return Err(format!("This has no size along {name}."));
        }
        if new <= 0.0 || !new.is_finite() {
            return Err(format!(
                "The new size along {name} would be {new} m, and it is {old} m now. Give one \
                 above 0."
            ));
        }
        by[axis] = new / old;
        around += ways[axis]
            * match keep[axis] {
                Keep::Low => -old / 2.0,
                Keep::Middle => 0.0,
                Keep::High => old / 2.0,
            };
    }
    Ok((Change::Scale { by, axes: along }, around))
}

/// The box around a model along its own axes, where its middle is.
fn turned_box(model: &PlacedModel) -> Option<(Vec3, Vec3)> {
    let shape = model.shape.as_ref()?;
    let middle = (shape.min + shape.max) / 2.0;
    let middle = model.transform().transform_point3(middle);
    let half = (shape.max - shape.min) / 2.0 * model.scale;
    Some((middle - half, middle + half))
}

/// The lines of copies, each this much further than the one before. As with those of the
/// window, their entities get names that are free, and comments stay with the original.
/// What follows a path brings the path, and a path what follows it. An entity that names
/// one shares it with its copy, as two trains on the same rails do.
pub fn copied(
    lines: &BTreeSet<usize>,
    (map, text): (&Map, &str),
    by: Vec3,
    count: usize,
    types: &EntityTypes,
) -> Result<Vec<String>, String> {
    let members = members(map);
    if let Some(line) = lines.iter().find(|line| !members.contains(line)) {
        return Err(format!("Line {line} has nothing that can be copied."));
    }
    let lines: Vec<usize> = with_paths(map, &with_followers(map, lines))
        .into_iter()
        .collect();
    let mut names = Names::new(map);
    let (mut all, mut length) = (Vec::new(), text.len());
    for i in 1..=count {
        let new = copies_with(&lines, (map, text), by * i as f32, &mut names, types);
        let new = new
            .iter()
            .map(|line| without_comment(line).trim_end().to_owned());
        let new: Vec<String> = new.collect();
        length += new.iter().map(|line| line.len() + 1).sum::<usize>();
        if length > map_api::MAX_FILE_BYTES {
            return Err("The map would be too large. Make fewer copies.".into());
        }
        all.extend(new);
    }
    Ok(all)
}

/// The walls, floor and ceiling in the place of a box.
pub fn hollowed(shape: &str, wall: f32) -> Result<Vec<String>, String> {
    if !wall.is_finite() || wall < 0.01 {
        return Err("Walls must be at least 0.01 m thick.".into());
    }
    let shape = ShapeLine::new(shape).ok_or(split::NO_BOX)?;
    let room = split::hollowed(&shape, wall);
    room.map_err(|why| why.replace(split::SMALLER_GRID, "Make them thinner."))
}

/// The shapes in the place of the one on this line, cut through a point across `axis`.
/// `keep` is 0 for only the part behind that, and 1 for only the one where the axis points.
pub fn cut(
    (map, text): (&Map, &str),
    line: usize,
    axis: Vec3,
    through: Vec3,
    keep: Option<usize>,
) -> Result<Vec<String>, String> {
    let shape = line.checked_sub(1).and_then(|i| text.lines().nth(i));
    let shape = shape.and_then(ShapeLine::new);
    let solids = Solid::of(map, line);
    let shape = shape
        .filter(|_| !solids.is_empty())
        .ok_or("Only solid shapes that follow no path can be cut.")?;
    let normal = axis.as_dvec3().try_normalize();
    let normal = normal.filter(|_| through.is_finite());
    let normal = normal.ok_or("A cut needs an axis that is not 0 0 0, and a finite point.")?;
    let main = normal.abs().max_position();
    let plane = Plane {
        normal,
        distance: normal.dot(tidy(through)),
    };
    let place = Cut {
        plane,
        straight: (normal[main].abs() > 1.0 - 1e-12).then(|| (main, through[main])),
    };
    split::cut(&shape, &solids, &place, keep).map_err(|why| match why {
        split::BESIDE => "The cut doesn't go through the shape.".into(),
        why => why.into(),
    })
}

/// What lines say after the entity on this line got another name, by their numbers. Its
/// shapes, models, marks and lights follow, and so do links to it, if nothing else has the old name.
pub fn renamed(
    (map, text): (&Map, &str),
    line: usize,
    new: &str,
    types: &EntityTypes,
) -> Result<BTreeMap<usize, String>, String> {
    let mut changed = BTreeMap::new();
    let mut entities = map.entities.iter();
    let Some(entity) = entities.find(|entity| entity.line == Some(line)) else {
        return Ok(changed);
    };
    let old = name_of(&entity.properties);
    let same = map.entities.iter();
    let same = same.filter(|other| name_of(&other.properties) == old);
    let old = old.filter(|_| same.count() == 1);
    let texts: Vec<&str> = text.lines().collect();
    let shape = |line: usize| ShapeLine::new(texts.get(line - 1)?);

    for entity in &map.entities {
        let Some(at) = entity.line else {
            continue;
        };
        let mut values = Vec::new();
        for (i, (property, value)) in entity.properties.iter().enumerate() {
            let value = match kind(types, &entity.type_name, property) {
                _ if property == "name" => (at == line).then(|| new.to_owned()),
                Some(Kind::Name) => (old == Some(value.as_str())).then(|| new.to_owned()),
                Some(Kind::Links) => {
                    let words = value.split_whitespace();
                    let is_linked = words.clone().any(|word| old == Some(word));
                    if is_linked && new.contains(char::is_whitespace) {
                        return Err(format!(
                            "Other entities link to this one, and links are separated by spaces. \
                             So {new:?} can't be its name."
                        ));
                    }
                    let new = words.map(|word| if old == Some(word) { new } else { word });
                    is_linked.then(|| new.collect::<Vec<_>>().join(" "))
                }
                Some(Kind::Path) | None => None,
            };
            values.extend(value.map(|value| (i, value)));
        }
        if let Some(shape) = shape(at).filter(|_| !values.is_empty()) {
            changed.insert(at, shape.with_values(values));
        }
    }
    let has_name = entity.properties.iter().any(|(name, _)| name == "name");
    if let Some(shape) = shape(line).filter(|_| !has_name) {
        let new = shape.with_new("name", new);
        changed.insert(line, shape.replaced(vec![new]));
    }
    let own = parts(map).filter(|(_, owner)| owner.line == Some(line));
    for line in own.filter_map(|(line, _)| line) {
        if let Some(shape) = shape(line) {
            changed.insert(line, shape.with_owner(Some(new)));
        }
    }
    for line in switched(map).filter_map(|(i, switch)| i.filter(|_| switch.line == Some(line))) {
        let now = changed.get(&line).cloned();
        let now = now.or_else(|| Some(text.lines().nth(line - 1)?.to_owned()));
        if let Some(now) = now
            && let Some(shape) = ShapeLine::new(&now)
        {
            changed.insert(line, shape.with_switch(new));
        }
    }
    Ok(changed)
}

/// The forces and waters that only what is on these lines switches, as they are without it: always
/// as strong as they say. Those that are gone too are left out.
pub fn unswitched((map, text): (&Map, &str), gone: &BTreeSet<usize>) -> BTreeMap<usize, String> {
    let is_gone = |line: Option<usize>| line.is_some_and(|line| gone.contains(&line));
    let left = switched(map).filter(|(line, switch)| is_gone(switch.line) && !is_gone(*line));
    let texts: Vec<&str> = text.lines().collect();
    let free = left.filter_map(|(line, _)| {
        let text = texts.get(line?.checked_sub(1)?)?;
        Some((line?, ShapeLine::new(text)?.without_switch()))
    });
    free.collect()
}

/// The line of an entity after it got a link to the one called `to`, or why it can't.
/// Without `property`, its type must have only one for links.
pub fn linked(
    (entity, text): (&Entity, &str),
    to: &str,
    property: Option<&str>,
    types: &EntityTypes,
) -> Result<String, String> {
    let type_name = &entity.type_name;
    let known = types.get(type_name);
    let known = known.ok_or_else(|| format!("No entity type is called {type_name:?}."))?;
    let is_link = |p: &&Property| {
        p.role == Role::Links || p.role == Role::Setting && matches!(p.default, Value::Entity(_))
    };
    let links: Vec<&Property> = known.properties().iter().filter(is_link).collect();
    let names: Vec<&str> = links.iter().map(|p| p.name.as_str()).collect();
    let wanted = property.or(names.first().copied().filter(|_| names.len() == 1));
    let found = links.iter().find(|p| Some(p.name.as_str()) == wanted);
    let link = found.ok_or_else(|| match (names.len(), property) {
        (0, _) => format!("A {type_name} has no links to other entities."),
        (_, Some(name)) => {
            let names = names.join(", ");
            format!("{name:?} of a {type_name} is not for links. These are: {names}.")
        }
        _ => {
            let names = names.join(", ");
            format!("A {type_name} has several properties for links. Say which: {names}.")
        }
    })?;
    let written = entity.properties.iter().enumerate();
    let mut written = written.filter(|(_, (name, _))| *name == link.name);
    let old = written.next();
    let mut value = to.to_owned();
    if link.role == Role::Links {
        if to.contains(char::is_whitespace) {
            return Err(format!(
                "Links are separated by spaces, so the name {to:?} can't be one. Rename that \
                 entity first."
            ));
        }
        let default = match &link.default {
            Value::Text(text) => text.as_str(),
            _ => "",
        };
        let before = old.map_or(default, |(_, (_, value))| value);
        if before.split_whitespace().any(|word| word == to) {
            return Ok(text.into());
        }
        value = format!("{before} {to}").trim().to_owned();
    }
    let shape = ShapeLine::new(text).ok_or("This line can't be read.")?;
    Ok(match old {
        Some((i, _)) => shape.with_values(vec![(i, value)]),
        None => shape.replaced(vec![shape.with_new(&link.name, &value)]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min 0 0 0 max 1 2 3 texture a\n";

    #[test]
    fn a_line_that_is_not_there_has_no_size() {
        let map = map_text::parse(MAP.as_bytes()).unwrap();
        let resize = |line| {
            let lines = BTreeSet::from([line]);
            let keep = [Keep::Low; 3];
            resizing(&lines, (&map, MAP), Axes::Own, keep, |_, old| {
                Some(old * 2.0)
            })
        };
        for line in [0, 1, 9, usize::MAX] {
            assert!(resize(line).is_err(), "{line}");
        }
        let by = Vec3::splat(2.0);
        let axes = Axes::Own;
        assert_eq!(resize(3), Ok((Change::Scale { by, axes }, Vec3::ZERO)));
    }
}
