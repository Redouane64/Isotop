// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What each step does. The code of the tools in the window calculates it, so both give
//! the same map.

use super::draft::{Changes, Draft, Refused};
use super::{
    Added, AxesOf, Axis, AxisName, CutBy, CutPart, Given, KeptSide, Lay, LinkTo, NewEntity,
    NewThing, Parts, PointChange, PutOn, Scale, Step,
};
use glam::Vec3;
use map_api::{Entity, NamedPath};
use path_tools::sets::{Options, Set, only_new};
use paths::Path;
use shape_tools::alter::{
    Keep, Owner, copied, cut, hollowed, linked, moved_to, renamed, resizing, unswitched,
    with_shapes,
};
use shape_tools::change::{Axes, Change, axes, changed, middle};
use shape_tools::path::{Bend, bent, path_line, renamed_path, tidy, with_followers};
use shape_tools::ride::put_on_path;
use std::collections::{BTreeMap, BTreeSet};
use world::{EntityType, EntityTypes, Property, Role, Value};

type Lines = BTreeSet<usize>;

/// Names that an error lists.
const MAX_NAMES: usize = 30;
const MAX_COPIES: usize = 100;

const ACTS: &str = "set, move, rotate, scale, resize, grow, copy, delete, hollow, cut, \
                    make_entity, add_to, release, link, points, lay, put_on or add";

/// Makes one step, and returns the things that it is about. `made` has those of the steps
/// before it.
pub fn make(
    draft: &mut Draft,
    step: &Step,
    made: &[Vec<usize>],
    types: &EntityTypes,
    sets: &BTreeMap<String, Set>,
) -> Result<Vec<usize>, Refused> {
    check(step)?;
    if let Some(added) = &step.add {
        let end = added.iter().map(|new| added_line(new, types));
        return draft.change(Changes {
            end: end.collect::<Result<_, _>>()?,
            ..Changes::default()
        });
    }
    let base = chosen(draft, step, made)?;
    let does_take_shapes = step.hollow.is_some()
        || step.cut.is_some()
        || step.make_entity.is_some()
        || step.add_to.is_some()
        || step.release
        || step.side.is_some();
    let parts = step.parts.unwrap_or(match does_take_shapes {
        true => Parts::Shapes,
        false => Parts::Both,
    });
    let mut lines = in_parts(draft, &base, parts)?;
    if step.hollow.is_some() || step.cut.is_some() || step.side.is_some() {
        // Only the shapes of an entity can do this, not its marks, lights and forces.
        let is_other = |line: &usize| {
            let kind = draft.line(*line).and_then(map_text::kind);
            matches!(kind, Some("light" | "mark" | "force"))
        };
        lines.retain(|line| base.contains(line) || !is_other(line));
        if lines.is_empty() {
            return Err("these entities have no shapes".into());
        }
    }
    let mut changes = Changes::default();
    // Of what a step makes, only the new things count.
    let mut is_only_new = false;
    if let Some(values) = &step.set {
        changes.texts = match &step.side {
            Some(side) => with_side_values(draft, &lines, side, values)?,
            None => {
                let is_exact = step.lines.is_some() && step.parts.is_none();
                let lines = if is_exact { &base } else { &lines };
                with_values(draft, lines, values, is_exact, types)?
            }
        };
    } else if let Some((change, around)) = motion(draft, step, &lines)? {
        if parts == Parts::Entity && with_shapes(&draft.map, &lines) != lines {
            return Err("an entity moves together with its shapes. Leave parts out".into());
        }
        let new = changed(&lines, (&draft.map, &draft.text), types, &change, around);
        changes.texts = new.map_err(|why| draft.with_old_number(&why))?;
    } else if let Some(copies) = &step.copy {
        let by = finite("copy.by", copies.by)?;
        if !(1..=MAX_COPIES).contains(&copies.count) {
            return Err("copy.count must be from 1 to 100".into());
        }
        let map = (&draft.map, draft.text.as_str());
        let new = copied(&lines, map, by, copies.count, types);
        let new = new.map_err(|why| draft.with_old_number(&why))?;
        let last = lines.last().copied().unwrap_or_default();
        changes.before = BTreeMap::from([(last + 1, new)]);
        if draft.line(last + 1).is_none() {
            changes.end = changes.before.pop_first().unwrap_or_default().1;
        }
        is_only_new = true;
    } else if step.delete {
        changes.gone = with_followers(&draft.map, &lines);
        changes.texts = unswitched((&draft.map, &draft.text), &changes.gone);
    } else if let Some(points) = &step.points {
        changes.texts = bends(draft, &lines, points)?;
    } else if let Some(lay) = &step.lay {
        changes.end = laid(draft, &lines, lay, sets)?;
        is_only_new = true;
    } else if let Some(PutOn { path, height }) = &step.put_on {
        let map = (&draft.map, draft.text.as_str());
        let new = put_on_path(&lines, map, path, *height, types);
        changes.texts = new.map_err(|why| draft.with_old_number(&why))?;
    } else if step.hollow.is_some() || step.cut.is_some() {
        for line in &lines {
            let new = match (step.hollow, &step.cut) {
                (Some(wall), _) => hollowed(draft.line(*line).unwrap_or_default(), wall),
                (_, Some(by)) => cut_by(draft, *line, by),
                _ => break,
            };
            let new = new.map_err(|why| about(draft, *line, &why))?;
            changes.before.insert(*line, new);
        }
        changes.gone = lines.clone();
    } else if let Some(link) = &step.link {
        changes.texts = links(draft, &lines, link, types)?;
    } else {
        changes = owned(draft, step, &lines, types)?;
    }
    let things = lines.iter().filter_map(|line| draft.thing(*line));
    let things: Vec<usize> = things.collect();
    let mut new = draft.change(changes)?;
    if !is_only_new {
        new.extend(things);
    }
    Ok(new)
}

/// Refuses inputs that don't belong together, which would do nothing otherwise.
fn check(step: &Step) -> Result<(), Refused> {
    let is_sized = step.resize.is_some() || step.grow.is_some();
    let is_turned = step.rotate.is_some() || step.scale.is_some();
    let acts = [
        step.set.is_some(),
        step.shift.is_some(),
        step.rotate.is_some(),
        step.scale.is_some(),
        step.resize.is_some(),
        step.grow.is_some(),
        step.copy.is_some(),
        step.delete,
        step.hollow.is_some(),
        step.cut.is_some(),
        step.make_entity.is_some(),
        step.add_to.is_some(),
        step.release,
        step.link.is_some(),
        step.points.is_some(),
        step.lay.is_some(),
        step.put_on.is_some(),
        step.add.is_some(),
    ];
    let acts = acts.into_iter().filter(|is_there| *is_there).count();
    if acts != 1 {
        let message = format!("a step does one thing, and this one does {acts}");
        return Err(Refused::new(message, format!("give it one of {ACTS}")));
    }
    let choices = [
        step.names.is_some(),
        step.paths.is_some(),
        step.lines.is_some(),
        step.new.is_some(),
    ];
    let choices = choices.into_iter().filter(|is_there| *is_there).count();
    if step.add.is_some() && (choices > 0 || step.parts.is_some()) {
        return Err(
            "add makes new things, so it can't have names, paths, lines, new or parts".into(),
        );
    }
    if step.add.is_none() && choices != 1 {
        let message = format!("a step chooses things in one way, and this one in {choices}");
        return Err(Refused::new(
            message,
            "give it one of names, paths, lines or new",
        ));
    }
    for (name, is_there, needed, does_fit) in [
        ("side", step.side.is_some(), "set", step.set.is_some()),
        ("keep", step.keep.is_some(), "resize or grow", is_sized),
        (
            "around",
            step.around.is_some(),
            "rotate or scale",
            is_turned,
        ),
        (
            "axes",
            step.axes.is_some(),
            "move, rotate, scale, resize or grow",
            is_sized || is_turned || step.shift.is_some(),
        ),
    ] {
        if is_there && !does_fit {
            return Err(format!("{name} works only with {needed}").into());
        }
    }
    Ok(())
}

/// The lines that a step names, without the shapes of entities.
fn chosen(draft: &Draft, step: &Step, made: &[Vec<usize>]) -> Result<Lines, Refused> {
    let mut lines = Lines::new();
    if let Some(old) = &step.lines {
        lines = draft.now_of(old)?;
    } else if let Some(number) = step.new {
        let things = made.get(number).ok_or_else(|| match made.len() {
            0 => "new needs an earlier step, and this is the first".to_owned(),
            count => format!("new must be from 0 to {}, not {number}", count - 1),
        })?;
        lines.extend(draft.lines_of(things));
        if lines.is_empty() {
            return Err(format!("nothing that steps[{number}] made is still there").into());
        }
    }
    for name in step.names.iter().flatten() {
        let found = named(draft, name)?;
        lines.extend(found.iter().filter_map(|entity| entity.line));
    }
    for name in step.paths.iter().flatten() {
        lines.extend(path_called(draft, name)?.line);
    }
    match lines.is_empty() {
        true => Err("the list of what to change is empty".into()),
        false => Ok(lines),
    }
}

fn path_called<'a>(draft: &'a Draft, name: &str) -> Result<&'a NamedPath, Refused> {
    let paths = &draft.map.paths;
    paths.iter().find(|path| path.name == name).ok_or_else(|| {
        let names = listed(paths.iter().map(|path| path.name.as_str()));
        let fix = match names.is_empty() {
            true => format!("add one first, such as: path {name} at 0 0 0 at 9 0 0"),
            false => format!("the paths of this map are {names}"),
        };
        Refused::new(format!("no path is called {name:?}"), fix)
    })
}

/// The chosen paths with other points.
fn bends(
    draft: &Draft,
    lines: &Lines,
    points: &[PointChange],
) -> Result<BTreeMap<usize, String>, Refused> {
    let from_zero = |point: usize| {
        let point = point.checked_sub(1);
        point.ok_or_else(|| Refused::from("the points of a path count from 1"))
    };
    let place = |place: [f32; 3]| finite("a point", place).map(tidy);
    let mut texts = BTreeMap::new();
    for line in lines {
        let mut text = draft.line(*line).unwrap_or_default().to_owned();
        for change in points {
            let count = path_line(&text).map_or(0, |path| path.path_points().len());
            let bend = match *change {
                PointChange::Move { point, to } => Bend::Move {
                    point: from_zero(point)?,
                    to: place(to)?,
                },
                PointChange::Radius { point, radius } => Bend::Radius {
                    point: from_zero(point)?,
                    radius: radius.map(|radius| tidy(Vec3::splat(radius)).x),
                },
                PointChange::Add { at, after } => Bend::Add {
                    point: after.unwrap_or(count),
                    at: place(at)?,
                },
                PointChange::Remove { point } => Bend::Remove {
                    point: from_zero(point)?,
                },
            };
            text = bent(&text, bend).map_err(|why| about(draft, *line, &why))?;
        }
        texts.insert(*line, text);
    }
    Ok(texts)
}

/// New lines that follow the chosen paths. Without what another path already has in the
/// same place, where two share a track.
fn laid(
    draft: &Draft,
    lines: &Lines,
    lay: &Lay,
    sets: &BTreeMap<String, Set>,
) -> Result<Vec<String>, Refused> {
    let set = sets.get(&lay.set).ok_or("this set is not there")?;
    let options = Options {
        width: lay.width,
        materials: lay.materials.clone(),
        height: lay.height,
    };
    let paths = &draft.map.paths;
    let followers = draft.map.followers.iter();
    let mut there: Vec<(usize, String)> = followers
        .filter_map(|follower| Some((follower.path, draft.line(follower.line?)?.to_owned())))
        .collect();
    let mut new = Vec::new();
    for line in lines {
        let path = paths.iter().position(|path| path.line == Some(*line));
        let path = path.ok_or_else(|| about(draft, *line, "only paths can have this"))?;
        for text in set.along(&paths[path].name, &options)? {
            let others = there.iter().filter(|(other, _)| *other != path);
            let others: Vec<(&Path, &str)> = others
                .filter_map(|(other, text)| Some((&paths.get(*other)?.path, text.as_str())))
                .collect();
            let parts = only_new(&text, &paths[path].path, &others);
            there.extend(parts.iter().map(|part| (path, part.clone())));
            new.extend(parts);
        }
    }
    Ok(new)
}

/// All entities with this name.
fn named<'a>(draft: &'a Draft, name: &str) -> Result<Vec<&'a Entity>, Refused> {
    let entities = draft.map.entities.iter();
    let found: Vec<&Entity> = entities.filter(|e| name_of(e) == Some(name)).collect();
    if !found.is_empty() {
        return Ok(found);
    }
    let names: BTreeSet<&str> = draft.map.entities.iter().filter_map(name_of).collect();
    let fix = match names.is_empty() {
        true => "no entity of this map has a name, so choose them with lines".into(),
        false => format!("the names in this map are {}", listed(names)),
    };
    Err(Refused::new(format!("no entity is called {name:?}"), fix))
}

fn name_of(entity: &Entity) -> Option<&str> {
    let (_, name) = entity.properties.iter().find(|(name, _)| name == "name")?;
    Some(name)
}

fn listed<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.into_iter().collect();
    let shown = names[..names.len().min(MAX_NAMES)].join(", ");
    match names.len().checked_sub(MAX_NAMES) {
        Some(more @ 1..) => format!("{shown} and {more} more"),
        _ => shown,
    }
}

fn is_path(draft: &Draft, line: usize) -> bool {
    draft.line(line).and_then(map_text::kind) == Some("path")
}

fn entity_on(draft: &Draft, line: usize) -> Option<&Entity> {
    let mut entities = draft.map.entities.iter();
    entities.find(|entity| entity.line == Some(line))
}

/// The lines of these things and of the shapes of their entities, as far as `parts` says.
fn in_parts(draft: &Draft, base: &Lines, parts: Parts) -> Result<Lines, Refused> {
    let mut lines = with_shapes(&draft.map, base);
    let is_entity = |line: &usize| draft.line(*line).and_then(map_text::kind) == Some("entity");
    match parts {
        Parts::Both => {}
        Parts::Entity => lines.retain(is_entity),
        Parts::Shapes => lines.retain(|line| !is_entity(line)),
    }
    match (lines.is_empty(), parts) {
        (true, Parts::Entity) => Err("there is no entity among these things".into()),
        (true, _) => Err("these entities have no shapes".into()),
        _ => Ok(lines),
    }
}

/// Such as `the box on line 7: why`.
fn about(draft: &Draft, line: usize, why: &str) -> Refused {
    let text = draft.line(line).unwrap_or_default();
    let kind = map_text::kind(text).unwrap_or("text");
    let entity = entity_on(draft, line);
    let name = entity.and_then(name_of);
    let what = match (entity, name) {
        (Some(entity), Some(name)) => format!("{} {name:?}", entity.type_name),
        (Some(entity), None) => entity.type_name.clone(),
        _ => kind.into(),
    };
    // The name can have numbers too.
    let line = draft.with_old_number(&format!("line {line}"));
    format!("the {what} on {line}: {why}").into()
}

impl Given {
    /// As a map writes it.
    fn text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Number(number) => number.to_string(),
            Self::Flag(is_on) => is_on.to_string(),
            Self::Numbers(numbers) => {
                let numbers: Vec<_> = numbers.iter().map(f64::to_string).collect();
                numbers.join(" ")
            }
        }
    }
}

fn with_side_values(
    draft: &Draft,
    lines: &Lines,
    side: &str,
    values: &BTreeMap<String, Option<Given>>,
) -> Result<BTreeMap<usize, String>, Refused> {
    let mut texts = BTreeMap::new();
    for line in lines {
        let mut text = draft.line(*line).unwrap_or_default().to_owned();
        for (name, value) in values {
            let value = value.as_ref().map(Given::text);
            let new = map_text::with_side(&text, side, name, value.as_deref());
            text = new.map_err(|why| about(draft, *line, &why))?;
        }
        texts.insert(*line, text);
    }
    Ok(texts)
}

/// Whether a line can have a value with this name.
fn can_have(draft: &Draft, line: usize, name: &str, types: &EntityTypes) -> bool {
    let text = draft.line(line).unwrap_or_default();
    match entity_on(draft, line) {
        Some(entity) => {
            let known = types.get(&entity.type_name);
            name == "name"
                || known.is_none_or(|known| setting(known, name).is_some())
                || entity.properties.iter().any(|(other, _)| other == name)
        }
        None => {
            let known = map_text::kind(text).and_then(map_text::statement);
            known.is_some_and(|known| known.value(name).is_some())
        }
    }
}

fn setting<'a>(known: &'a EntityType, name: &str) -> Option<&'a Property> {
    let mut properties = known.properties().iter();
    properties.find(|p| p.name == name && p.role != Role::State)
}

/// The names of all values that a line can have.
fn known_values(draft: &Draft, line: usize, types: &EntityTypes) -> Vec<String> {
    let text = draft.line(line).unwrap_or_default();
    let known = map_text::kind(text).and_then(map_text::statement);
    if let Some(known) = known {
        let names = known.values.iter().map(|value| value.property.name.clone());
        return names.collect();
    }
    let known = entity_on(draft, line).and_then(|entity| types.get(&entity.type_name));
    known.map_or(Vec::new(), settings)
}

fn settings(known: &EntityType) -> Vec<String> {
    let own = known.properties().iter().filter(|p| p.role != Role::State);
    let own = own.map(|p| p.name.clone());
    [String::from("name")].into_iter().chain(own).collect()
}

/// Each value goes to the entity if it has one like that, and to the shapes otherwise.
/// Exact lines must all take it.
fn with_values(
    draft: &Draft,
    lines: &Lines,
    values: &BTreeMap<String, Option<Given>>,
    is_exact: bool,
    types: &EntityTypes,
) -> Result<BTreeMap<usize, String>, Refused> {
    let mut texts: BTreeMap<usize, String> = BTreeMap::new();
    // It changes other lines too.
    let new_name = values.get("name").and_then(Option::as_ref).map(Given::text);
    if let Some(new) = &new_name {
        let mut entities = lines
            .iter()
            .filter(|line| entity_on(draft, **line).is_some());
        let (first, more) = (entities.next(), entities.next());
        if more.is_some() {
            return Err("only one entity at a time can get a name".into());
        }
        if let Some(line) = first {
            check_line("name", new)?;
            texts = renamed((&draft.map, &draft.text), *line, new, types)?;
        }
    }
    let new_path = values.get("path").and_then(Option::as_ref);
    let mut paths = lines.iter().filter(|line| is_path(draft, **line));
    if let (Some(new), Some(line)) = (new_path, paths.next()) {
        if paths.next().is_some() {
            return Err("only one path at a time can get a name".into());
        }
        texts = renamed_path((&draft.map, &draft.text), *line, &new.text(), types)?;
    }
    for (name, value) in values {
        let takes = |line: &&usize| can_have(draft, **line, name, types);
        let (takers, others): (Vec<&usize>, Vec<&usize>) = lines.iter().partition(takes);
        if let Some(line) = others.first().filter(|_| is_exact || takers.is_empty()) {
            let mut fix = Vec::new();
            for line in others.iter().take(MAX_NAMES) {
                let known = known_values(draft, **line, types);
                fix.extend(
                    known
                        .into_iter()
                        .filter(|name| !fix.contains(name))
                        .collect::<Vec<_>>(),
                );
            }
            let Refused { message, .. } =
                about(draft, **line, &format!("it has no value {name:?}"));
            let fix = match fix.is_empty() {
                true => "use edit-map to change this line".into(),
                false => format!("it can have {}", fix.join(", ")),
            };
            return Err(Refused::new(message, fix));
        }
        let entities = takers
            .iter()
            .filter(|line| entity_on(draft, ***line).is_some());
        let entities: Vec<&usize> = entities.copied().collect();
        let takers = match is_exact || entities.is_empty() {
            true => takers,
            false => entities,
        };
        for line in takers {
            if name == "name" && new_name.is_some() || name == "path" && is_path(draft, *line) {
                continue;
            }
            let text = match texts.get(line) {
                Some(text) => text,
                None => draft.line(*line).unwrap_or_default(),
            };
            let known = entity_on(draft, *line).and_then(|e| types.get(&e.type_name));
            let value = value.as_ref().map(Given::text);
            let new = with_value(text, name, value.as_deref(), known);
            let new = new.map_err(|why| about(draft, *line, &why))?;
            texts.insert(*line, new);
        }
    }
    Ok(texts)
}

/// Gives a line a value that its type can read.
fn with_value(
    text: &str,
    name: &str,
    value: Option<&str>,
    known: Option<&EntityType>,
) -> Result<String, String> {
    let property = known.and_then(|known| setting(known, name));
    if let (Some(property), Some(value)) = (property, value)
        && !matches!(property.default, Value::Entity(_))
    {
        property.value(value).map_err(|error| error.to_string())?;
    }
    map_text::with_value(text, name, value)
}

fn check_line(name: &str, value: &str) -> Result<(), Refused> {
    match value.is_empty() || value.contains(char::is_control) {
        true => Err(format!(
            "{name} must be one line that is not empty, without control characters"
        )
        .into()),
        false => Ok(()),
    }
}

/// How a step moves, turns or scales, and around which point.
fn motion(draft: &Draft, step: &Step, lines: &Lines) -> Result<Option<(Change, Vec3)>, Refused> {
    let map = (&draft.map, draft.text.as_str());
    let along = match step.axes {
        Some(AxesOf::Own) => Axes::Own,
        _ => Axes::World,
    };
    let all = with_shapes(&draft.map, lines);
    let ways = axes(&all, &draft.text, along);
    let own = |way: Vec3| ways[0] * way.x + ways[1] * way.y + ways[2] * way.z;
    if let Some(by) = step.shift {
        return Ok(Some((Change::Move(own(finite("move", by)?)), Vec3::ZERO)));
    }
    if step.resize.is_some() || step.grow.is_some() {
        let keep = kept(step.keep.as_deref().unwrap_or_default())?;
        let new = |axis: usize, old: f32| match (step.resize, step.grow) {
            (Some(new), _) => new[axis],
            (_, Some(by)) => (by[axis] != 0.0).then(|| old + by[axis]),
            _ => None,
        };
        let change = resizing(lines, map, along, keep, new);
        return Ok(Some(change?));
    }
    let change = match (&step.rotate, step.scale) {
        (Some(rotate), _) => Change::Rotate {
            axis: own(way(rotate.axis)),
            degrees: rotate.degrees,
        },
        (_, Some(Scale::All(by))) => Change::Scale {
            by: Vec3::splat(by),
            axes: along,
        },
        (_, Some(Scale::Each(by))) => Change::Scale {
            by: by.into(),
            axes: along,
        },
        _ => return Ok(None),
    };
    let around = match step.around {
        Some(around) => finite("around", around)?,
        None => middle(map, lines).ok_or("this has no place")?,
    };
    Ok(Some((change, around)))
}

fn finite(name: &str, numbers: [f32; 3]) -> Result<Vec3, Refused> {
    let numbers = Vec3::from(numbers);
    match numbers.is_finite() {
        true => Ok(numbers),
        false => Err(format!("{name} needs numbers that are finite").into()),
    }
}

fn way(axis: Axis) -> Vec3 {
    match axis {
        Axis::Name(AxisName::X) => Vec3::X,
        Axis::Name(AxisName::Y) => Vec3::Y,
        Axis::Name(AxisName::Z) => Vec3::Z,
        Axis::Way(way) => way.into(),
    }
}

fn kept(sides: &[KeptSide]) -> Result<[Keep; 3], Refused> {
    let mut keep = [Keep::Middle; 3];
    for side in sides {
        let (axis, new) = match side {
            KeptSide::West => (0, Keep::Low),
            KeptSide::East => (0, Keep::High),
            KeptSide::South => (1, Keep::Low),
            KeptSide::North => (1, Keep::High),
            KeptSide::Bottom => (2, Keep::Low),
            KeptSide::Top => (2, Keep::High),
        };
        if keep[axis] != Keep::Middle && keep[axis] != new {
            return Err("only one of two opposite sides can stay where it is".into());
        }
        keep[axis] = new;
    }
    Ok(keep)
}

fn cut_by(draft: &Draft, line: usize, by: &CutBy) -> Result<Vec<String>, String> {
    let map = (&draft.map, draft.text.as_str());
    let through = match by.through {
        Some(through) => through.into(),
        None => middle(map, &Lines::from([line])).ok_or("it has no place")?,
    };
    let keep = match by.keep {
        Some(CutPart::Front) => Some(1),
        Some(CutPart::Back) => Some(0),
        _ => None,
    };
    cut(map, line, way(by.axis), through, keep)
}

fn links(
    draft: &Draft,
    lines: &Lines,
    link: &LinkTo,
    types: &EntityTypes,
) -> Result<BTreeMap<usize, String>, Refused> {
    named(draft, &link.to)?;
    let mut texts = BTreeMap::new();
    for line in lines {
        let Some(entity) = entity_on(draft, *line) else {
            continue;
        };
        let text = draft.line(*line).unwrap_or_default();
        let new = linked((entity, text), &link.to, link.property.as_deref(), types);
        texts.insert(*line, new.map_err(|why| about(draft, *line, &why))?);
    }
    match texts.is_empty() {
        true => Err("only entities can have links".into()),
        false => Ok(texts),
    }
}

/// Gives shapes to a new entity, to another one or to the world.
fn owned(
    draft: &Draft,
    step: &Step,
    lines: &Lines,
    types: &EntityTypes,
) -> Result<Changes, Refused> {
    let mut shapes = BTreeMap::new();
    for line in lines {
        let text = draft.line(*line).unwrap_or_default();
        let known = map_text::kind(text).and_then(map_text::statement);
        if known.is_none_or(|known| known.value("entity").is_none()) {
            return Err(about(
                draft,
                *line,
                "only shapes, models, marks, lights and forces can belong to an entity",
            ));
        }
        shapes.insert(*line, text);
    }
    let name = step
        .make_entity
        .as_ref()
        .and_then(|new| new.name.as_deref());
    let owner = if let Some(NewEntity {
        type_name, values, ..
    }) = &step.make_entity
    {
        if values.contains_key("name") {
            return Err("give the name beside the values, so that the shapes get it too".into());
        }
        if let Some(name) = name {
            check_line("name", name)?;
            if named(draft, name).is_ok() {
                let fix = "give it another name, or leave it out to get a free one";
                return Err(Refused::new(
                    format!("an entity is called {name:?} already"),
                    fix,
                ));
            }
        }
        Owner::New(known_type(type_name, types)?)
    } else if let Some(name) = &step.add_to {
        named(draft, name)?;
        Owner::Old(name)
    } else {
        Owner::World
    };
    let new = moved_to((&draft.map, types), &shapes, &owner, name);
    let (_, new) = new.ok_or("these shapes can't be read")?;
    let mut changes = Changes::default();
    for (line, mut new) in new {
        // A new entity comes in front of its first shape.
        match new.pop() {
            Some(shape) => drop(changes.texts.insert(line, shape)),
            None => drop(changes.gone.insert(line)),
        }
        if let (Some(entity), Some(wanted)) = (new.pop(), &step.make_entity) {
            let known = known_type(&wanted.type_name, types)?;
            let entity = with_all(entity, &wanted.values, &settings(known), Some(known))?;
            changes.before.insert(line, vec![entity]);
        }
    }
    Ok(changes)
}

fn known_type<'a>(name: &str, types: &'a EntityTypes) -> Result<&'a EntityType, Refused> {
    types.get(name).ok_or_else(|| {
        let names = listed(types.iter().map(EntityType::name));
        let fix = format!("the types are {names}. list-entity-types explains them");
        Refused::new(format!("no entity type is called {name:?}"), fix)
    })
}

/// A new line with values, in the order of those that it `can_have`.
fn with_all(
    mut line: String,
    values: &BTreeMap<String, Given>,
    can_have: &[String],
    known: Option<&EntityType>,
) -> Result<String, Refused> {
    let place = |name: &String| can_have.iter().position(|other| other == name);
    if let Some(name) = values.keys().find(|name| place(name).is_none()) {
        let what = known.map_or(line.as_str(), EntityType::name);
        let message = format!("a {what} has no value {name:?}");
        let fix = format!("it can have {}", can_have.join(", "));
        return Err(Refused::new(message, fix));
    }
    let mut values: Vec<_> = values.iter().collect();
    values.sort_by_key(|(name, _)| place(name));
    for (name, value) in values {
        line = with_value(&line, name, Some(&value.text()), known)?;
    }
    Ok(line)
}

fn added_line(new: &Added, types: &EntityTypes) -> Result<String, Refused> {
    let NewThing {
        kind,
        type_name,
        values,
    } = match new {
        Added::Line(line) if line.contains(['\n', '\r']) => {
            return Err("each text of add must be one line".into());
        }
        Added::Line(line) => return Ok(line.clone()),
        Added::Thing(thing) => thing,
    };
    if kind == "entity" {
        let known = type_name.as_deref().ok_or("an entity needs a type")?;
        let known = known_type(known, types)?;
        let line = format!("entity {}", known.name());
        return with_all(line, values, &settings(known), Some(known));
    }
    if type_name.is_some() {
        return Err(format!("only an entity has a type, not {kind:?}").into());
    }
    let statement = map_text::statement(kind).ok_or_else(|| {
        let names = map_text::statements().iter().map(|known| known.name);
        let fix = format!("a map can have entity, {}", listed(names));
        Refused::new(format!("nothing is called {kind:?}"), fix)
    })?;
    // Its color or name has no word in front of it, so there is something to replace.
    let start = match statement.name {
        "ambient" => "ambient 0 0 0".into(),
        "model" if values.contains_key("model") => "model none".into(),
        "path" if values.contains_key("path") => "path none".into(),
        "sprite" if values.contains_key("sprite") => "sprite none".into(),
        "mark" if values.contains_key("mark") => "mark none".into(),
        name => name.to_owned(),
    };
    let names = statement.values.iter();
    let names: Vec<_> = names.map(|value| value.property.name.clone()).collect();
    with_all(start, values, &names, None)
}
