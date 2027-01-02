// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The command that changes things of a map by their names, so that agents calculate
//! neither lines nor corners.

mod draft;
mod steps;

use crate::command_line::wrong;
use crate::edit::{self, Outcome, read_version};
use crate::edited::Line;
use crate::maps::load_parts;
use commands::{Command, Context, Error};
use draft::{Draft, Refused};
use map_api::Format;
use path_tools::sets::{SETS, Set};
use project::{FileKind, GroupPath, Workspace, revision};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shape_tools::{Group, MAX_GROUP_BYTES};
use std::collections::BTreeMap;

/// Lines that the result repeats with their text.
const MAX_SHOWN: usize = 100;
const MAX_STEPS: usize = 100;

pub fn commands() -> [Command; 1] {
    [Command::changes_project(
        "change-things",
        "Changes things of a map by the names of their entities, without calculating lines or \
         corners: sets values and materials, moves, turns, resizes, copies, deletes, hollows and \
         cuts, makes entities of shapes, links them, \
         bends paths, lays rails and roads along them, puts trains on them, and adds new things. Makes all steps in their \
         order as one change, or none. only_try shows what would happen. undo-map takes it \
         back. Example of steps: [{\"names\": [\"hall\"], \"grow\": [0.5, 0, 0]}, {\"names\": \
         [\"hall\"], \"side\": \"-y\", \"set\": {\"texture\": \"crate\"}}, {\"names\": [\"bell\"], \
         \"link\": {\"to\": \"hall\"}}]",
        change_things,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ChangeThings {
    /// Name of the project's folder.
    folder: String,
    /// The map, such as maps/start.map.
    map: String,
    /// The version that line numbers are from. Needed only if a step has lines. Refused
    /// if the map has changed since.
    #[serde(default)]
    revision: Option<String>,
    /// What to do, in this order. Each step chooses things with one of names, paths, lines
    /// or new, and does one thing with them. Only add chooses nothing.
    #[schemars(length(min = 1, max = 100))]
    steps: Vec<Step>,
    /// Changes nothing, and only says what the steps would do.
    #[serde(default)]
    only_try: bool,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Step {
    /// Chooses all entities with these names, and their shapes, models, marks and lights.
    names: Option<Vec<String>>,
    /// Chooses the paths with these names.
    paths: Option<Vec<String>>,
    /// Chooses things by their lines in that revision, whatever earlier steps did.
    lines: Option<Vec<usize>>,
    /// Chooses what an earlier step made or changed. The first step is 0. Of copy, only the
    /// copies.
    new: Option<usize>,
    /// Which part of chosen entities. Usually not needed: set finds the part that has the
    /// value, hollow, cut, side, make_entity, add_to and release take shapes, and all else
    /// takes both.
    parts: Option<Parts>,

    /// Gives values by name, as maps write them, such as {"speed": 3, "texture": "crate"}.
    /// null takes one out. A new name of an entity also changes its shapes, marks, lights and links to it,
    /// and a new path of a path, which is its name, what follows it.
    set: Option<BTreeMap<String, Option<Given>>>,
    /// Only with set: the side that gets its own texture, tile or shift, such as +x, -z or
    /// slope.
    side: Option<String>,
    /// Moves by this many metres along x, y and z.
    #[serde(rename = "move")]
    shift: Option<[f32; 3]>,
    /// Turns.
    rotate: Option<Rotate>,
    /// Makes this many times as large: one number, or one for each axis. Models take only
    /// one number.
    scale: Option<Scale>,
    /// Gives a new size in metres on x, y and z. null keeps it.
    resize: Option<[Option<f32>; 3]>,
    /// Adds this many metres to the size on x, y and z. Negative numbers make it smaller.
    grow: Option<[f32; 3]>,
    /// Only with resize and grow: the sides that stay where they are, such as ["-x", "-z"].
    /// The middle stays on the other axes.
    keep: Option<Vec<KeptSide>>,
    /// Only with rotate and scale: the point that stays where it is. Unless given, the
    /// middle, or the origin of a single model.
    around: Option<[f32; 3]>,
    /// Only with move, rotate, scale, resize and grow: world unless given. own are those of
    /// a single shape or model that is turned.
    axes: Option<AxesOf>,
    /// Puts copies further away. Their entities get free names, such as hall-2.
    copy: Option<Copies>,
    /// Only for paths: changes their points, in this order.
    #[schemars(length(min = 1, max = 100))]
    points: Option<Vec<PointChange>>,
    /// Only for paths: adds a ready set of lines that follow them, such as rails with sleepers.
    /// Where a path is the same as another one that has the same lines already, as at a
    /// switch, it gets none, so nothing lies there twice.
    lay: Option<Lay>,
    /// Puts trains and their shapes on a path, turned along it, and stops at the nearest place
    /// on it. For shapes that are no entity yet, use make_entity before.
    put_on: Option<PutOn>,
    /// true removes the things, and with a path what follows it.
    delete: bool,
    /// Makes rooms of boxes, with walls this thick in metres.
    #[schemars(range(min = 0.01))]
    hollow: Option<f32>,
    /// Cuts shapes in two.
    cut: Option<CutBy>,
    /// Makes a new entity of the shapes, such as a door.
    make_entity: Option<NewEntity>,
    /// Gives the shapes to the entity with this name. Lights too, which it then switches.
    add_to: Option<String>,
    /// true gives the shapes back to the world. An entity that needs shapes and has none
    /// left goes.
    release: bool,
    /// Lets the entity activate another one, besides those that it has.
    link: Option<LinkTo>,
    /// Adds new things at the end of the map.
    #[schemars(length(min = 1, max = 1000))]
    add: Option<Vec<Added>>,
}

/// The points of a path count from 1.
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum PointChange {
    /// Puts a point elsewhere.
    Move {
        /// Its number. The first point is 1.
        point: usize,
        /// Its new place, in metres.
        to: [f32; 3],
    },
    /// Of the bend at a point.
    Radius {
        /// Its number. The first point is 1.
        point: usize,
        /// In metres. As large as fits unless given.
        #[serde(default)]
        radius: Option<f32>,
    },
    /// Adds a point.
    Add {
        /// Its place, in metres.
        at: [f32; 3],
        /// The point that it comes after. 0 is the start, and the last one counts unless given.
        #[serde(default)]
        after: Option<usize>,
    },
    /// Removes a point. A path keeps at least 2, or 3 if it is closed.
    Remove {
        /// Its number. The first point is 1.
        point: usize,
    },
}

#[derive(Deserialize, JsonSchema)]
struct Lay {
    /// rails, road, tunnel, or a group of the project with one path and what follows it, such
    /// as groups/fence.group.
    set: String,
    /// From the left to the right side, in metres. That of the set unless given.
    #[serde(default)]
    #[schemars(range(min = 0.01, max = 100.0))]
    width: Option<f64>,
    /// Other materials for those of the set, such as {"metal": "steel"}. rails have metal and
    /// planks, a road concrete and tiles, and a tunnel concrete and bricks.
    #[serde(default)]
    materials: BTreeMap<String, String>,
    /// How far above the path the set lies, in metres. Below it if negative. 0 is for a path
    /// on the ground. rails are 0.2 high, so -0.2 is for a path along their tops.
    #[serde(default)]
    #[schemars(range(min = -100.0, max = 100.0))]
    height: f64,
}

#[derive(Deserialize, JsonSchema)]
struct PutOn {
    /// The name of the path. The entity gets it too. Its shapes go to the nearest place on it.
    path: String,
    /// How far their lower side is above the path, in metres. Unless given, they stand on what
    /// lies along it, such as rails.
    #[serde(default)]
    height: Option<f32>,
}

#[derive(Clone, Copy, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Parts {
    /// Only the line of the entity.
    Entity,
    Shapes,
    Both,
}

/// A value of a line.
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum Given {
    Text(String),
    Number(f64),
    Flag(bool),
    Numbers(Vec<f64>),
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum AxisName {
    X,
    Y,
    Z,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(untagged)]
enum Axis {
    Name(AxisName),
    Way([f32; 3]),
}

#[derive(Deserialize, JsonSchema)]
struct Rotate {
    /// x, y or z, or a direction as three numbers. z turns on the floor.
    axis: Axis,
    /// Counter-clockwise, seen from where the axis points to. From above for z.
    degrees: f64,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(untagged)]
enum Scale {
    All(f32),
    Each([f32; 3]),
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
enum KeptSide {
    #[serde(rename = "-x")]
    West,
    #[serde(rename = "+x")]
    East,
    #[serde(rename = "-y")]
    South,
    #[serde(rename = "+y")]
    North,
    #[serde(rename = "-z")]
    Bottom,
    #[serde(rename = "+z")]
    Top,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum AxesOf {
    World,
    Own,
}

#[derive(Deserialize, JsonSchema)]
struct Copies {
    /// How far each is from the one before, in metres.
    by: [f32; 3],
    /// How many.
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = 100))]
    count: usize,
}

fn one() -> usize {
    1
}

#[derive(Deserialize, JsonSchema)]
struct CutBy {
    /// The way across the cut: x, y or z, or a direction as three numbers. z cuts level.
    axis: Axis,
    /// A point that it goes through. The middle of each shape unless given.
    #[serde(default)]
    through: Option<[f32; 3]>,
    /// Which parts stay. Both unless given.
    #[serde(default)]
    keep: Option<CutPart>,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum CutPart {
    Both,
    /// The part towards which the axis points.
    Front,
    Back,
}

#[derive(Deserialize, JsonSchema)]
struct NewEntity {
    /// Its type, as list-entity-types names it.
    #[serde(rename = "type")]
    type_name: String,
    /// Its name. A free one unless given, such as door-1.
    #[serde(default)]
    name: Option<String>,
    /// Its values, as for set.
    #[serde(default)]
    values: BTreeMap<String, Given>,
}

#[derive(Deserialize, JsonSchema)]
struct LinkTo {
    /// The name of the entity that gets activated.
    to: String,
    /// The property that holds the link. Needed only if the type has several.
    #[serde(default)]
    property: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum Added {
    /// A whole line, as maps write it.
    Line(String),
    Thing(NewThing),
}

#[derive(Deserialize, JsonSchema)]
struct NewThing {
    /// What it is: entity, light, spawn, box or another statement of maps.
    kind: String,
    /// Only for an entity: its type, as list-entity-types names it.
    #[serde(default, rename = "type")]
    type_name: Option<String>,
    /// Its values by name, as for set, such as {"at": [0, 0, 2.8], "radius": 8}. The name
    /// of an entity is one too.
    #[serde(default)]
    values: BTreeMap<String, Given>,
}

#[derive(Serialize, JsonSchema)]
struct ThingsChanged {
    #[serde(flatten)]
    outcome: Outcome,
    /// For each step, the lines that its things have now. Without those that it deleted.
    steps: Vec<Vec<usize>>,
    /// What the changed and new lines say now. The first 100.
    lines: Vec<Line>,
    /// The lines that are gone, with the numbers that they had. The first 100.
    gone: Vec<Line>,
}

fn change_things(context: &mut Context, input: ChangeThings) -> Result<ThingsChanged, Error> {
    let (folder, map) = (&input.folder, &input.map);
    let old = match &input.revision {
        Some(revision) => read_version(context, FileKind::Map, folder, map, revision)?,
        None => {
            if let Some(i) = input.steps.iter().position(|step| step.lines.is_some()) {
                let expected = "the revision that the lines are from, as read-map gave it";
                let found = format!("nothing, but steps[{i}] has lines");
                return Err(wrong("revision", expected, &found));
            }
            let bytes = context
                .get::<Workspace>()?
                .read(FileKind::Map, folder, map)?;
            read_version(context, FileKind::Map, folder, map, &revision(&bytes))?
        }
    };
    if input.steps.len() > MAX_STEPS {
        let found = input.steps.len().to_string();
        return Err(wrong("steps", "at most 100 steps", &found));
    }
    let (maps, mut registry) = load_parts(context, Some(folder))?;
    let format = registry.take().map_err(Error::failed)?;
    let sets = read_sets(context, &input, format)?;
    let types = maps.entity_types(&mut registry).0;
    let assets = maps.assets(registry.take().unwrap_or_default());
    let failed = |message: String, fix: Option<String>| Error::Failed {
        message,
        file: Some(format!("{folder}/{map}")),
        line: None,
        fix,
    };
    let draft = Draft::new(&old, format, assets).map_err(|error| Error::Failed {
        message: error.message,
        file: Some(format!("{folder}/{map}")),
        line: error.line,
        fix: error.fix,
    });
    let mut draft = draft?;
    let mut made: Vec<Vec<usize>> = Vec::new();
    for (i, step) in input.steps.iter().enumerate() {
        let things = steps::make(&mut draft, step, &made, &types, &sets);
        let things = things.map_err(|Refused { message, fix }| {
            failed(
                format!("nothing was changed: steps[{i}]: {}", message.trim_end()),
                fix,
            )
        })?;
        made.push(things);
    }
    let edits = draft.edits();
    let only_try = input.only_try || edits.is_empty();
    let edited = edit::change(context, folder, map, &old, edits, only_try)?;
    Ok(ThingsChanged {
        outcome: edited.outcome,
        steps: made.iter().map(|things| draft.lines_of(things)).collect(),
        lines: draft.new_lines().take(MAX_SHOWN).collect(),
        gone: draft.gone().take(MAX_SHOWN).collect(),
    })
}

/// The sets that the steps lay along paths, by the names that they have there.
fn read_sets(
    context: &Context,
    input: &ChangeThings,
    format: Format,
) -> Result<BTreeMap<String, Set>, Error> {
    let mut sets = BTreeMap::new();
    for (i, step) in input.steps.iter().enumerate() {
        let Some(Lay { set: name, .. }) = &step.lay else {
            continue;
        };
        let own = SETS.iter().find(|(own, _)| own == name);
        let text = match own {
            Some((_, text)) => (*text).to_owned(),
            None => {
                let file = GroupPath::new(name).ok_or_else(|| {
                    let names = SETS.map(|(name, _)| name).join(", ");
                    let expected = format!("{names}, or a group such as groups/fence.group");
                    wrong(
                        &format!("steps[{i}].lay.set"),
                        &expected,
                        &format!("{name:?}"),
                    )
                })?;
                let project = context.get::<Workspace>()?.open(&input.folder)?;
                let bytes = project.read_group(&file, MAX_GROUP_BYTES);
                let bytes = bytes.map_err(|error| error.inside(&input.folder))?;
                Group::read(&bytes, format).map_err(|error| Error::Failed {
                    message: error.message,
                    file: Some(format!("{}/{name}", input.folder)),
                    line: error.line,
                    fix: error.fix,
                })?;
                String::from_utf8_lossy(&bytes).into()
            }
        };
        let set = Set::new(&text).map_err(|why| Error::Failed {
            message: why,
            file: Some(format!("{}/{name}", input.folder)),
            line: None,
            fix: None,
        })?;
        sets.insert(name.clone(), set);
    }
    Ok(sets)
}
