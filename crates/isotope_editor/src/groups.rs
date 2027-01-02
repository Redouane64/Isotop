// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that save parts of a map as groups, and place them again.

use crate::command_line::wrong;
use crate::edit::{Edit, Edited, change, read_version};
use crate::maps::load_parts;
use commands::{Command, Context, Error};
use glam::Vec3;
use map_api::{Format, MAX_COORDINATE, MapError};
use project::{FileKind, GroupPath, Project, Workspace};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shape_tools::{Group, MAX_GROUP_BYTES};
use world::EntityTypes;

pub fn commands() -> [Command; 3] {
    [
        Command::read_only(
            "list-groups",
            "Lists the groups of a project: parts of maps that were saved to be used again.",
            list_groups,
        ),
        Command::changes_project(
            "save-group",
            "Saves lines of a map as a group in a new file, to place it again in any map of the \
             project: shapes, models, water, ladders, forces, lights, sprites, marks, player \
             starts, paths and entities. A shape, model, mark or light brings the entity that it belongs to.",
            save_group,
        ),
        Command::changes_project(
            "place-group",
            "Adds the lines of a group to a map. Its entities and paths get names that are still free, and \
             the links between them follow. only_try changes nothing and shows what would \
             happen. undo-map takes it back.",
            place_group,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct ListGroups {
    /// Name of the project's folder.
    folder: String,
}

#[derive(Serialize, JsonSchema)]
struct GroupList {
    /// All groups, sorted by name, such as groups/table.group.
    groups: Vec<String>,
}

fn list_groups(context: &Context, input: ListGroups) -> Result<GroupList, Error> {
    let project = context.get::<Workspace>()?.open(&input.folder)?;
    let groups = project.group_names();
    let groups = groups.map_err(|error| error.inside(&input.folder))?;
    Ok(GroupList { groups })
}

#[derive(Deserialize, JsonSchema)]
struct SaveGroup {
    /// Name of the project's folder.
    folder: String,
    /// The map, such as maps/start.map.
    map: String,
    /// The version that the line numbers are from, as read-map or the last
    /// change gave it. Refused if the map has changed since.
    revision: String,
    /// The numbers of the lines to save.
    #[schemars(length(min = 1))]
    lines: Vec<usize>,
    /// The new file, such as groups/table.group.
    group: String,
}

#[derive(Serialize, JsonSchema)]
struct Saved {
    /// The new file.
    group: String,
    /// What it says. The point 0 0 0 is where the group gets placed.
    lines: Vec<String>,
}

fn save_group(context: &mut Context, input: SaveGroup) -> Result<Saved, Error> {
    let folder = &input.folder;
    let text = read_version(context, FileKind::Map, folder, &input.map, &input.revision)?;
    let (_, mut registry) = load_parts(context, Some(folder))?;
    let format: Format = registry.take().map_err(Error::failed)?;
    let types: EntityTypes = registry.take().map_err(Error::failed)?;
    let failed = |error| in_file(&input.map, error).inside(folder);
    let map = (format.parse)(text.as_bytes()).map_err(failed)?;
    let file = Group::save(&input.lines, &map, &text, format, &types).map_err(failed)?;
    let workspace = context.get::<Workspace>()?;
    workspace.create_group(folder, &input.group, file.as_bytes())?;
    Ok(Saved {
        group: format!("{folder}/{}", input.group),
        lines: file.lines().map(String::from).collect(),
    })
}

#[derive(Deserialize, JsonSchema)]
struct PlaceGroup {
    /// Name of the project's folder.
    folder: String,
    /// The map, such as maps/start.map.
    map: String,
    /// The version of the map to change, as read-map or the last change gave it.
    /// Refused if the map has changed since.
    revision: String,
    /// The file of the group, such as groups/table.group.
    group: String,
    /// Where the middle of its lower side goes, in metres.
    at: [f32; 3],
    /// Changes nothing, and only says which lines the group would add.
    #[serde(default)]
    only_try: bool,
}

fn place_group(context: &mut Context, input: PlaceGroup) -> Result<Edited, Error> {
    let (folder, map) = (&input.folder, &input.map);
    let name = GroupPath::new(&input.group)
        .ok_or_else(|| wrong("group", GroupPath::EXPECTED, &format!("{:?}", input.group)))?;
    let at = Vec3::from(input.at);
    if at.abs().max_element() > MAX_COORDINATE {
        let expected = format!("numbers from -{MAX_COORDINATE} to {MAX_COORDINATE}");
        return Err(wrong("at", &expected, &at.to_string()));
    }
    let text = read_version(context, FileKind::Map, folder, map, &input.revision)?;
    let (maps, mut registry) = load_parts(context, Some(folder))?;
    let format: Format = registry.take().map_err(Error::failed)?;
    let into = (format.parse)(text.as_bytes());
    let into = into.map_err(|error| in_file(map, error).inside(folder))?;
    let project = context.get::<Workspace>()?.open(folder)?;
    let group = read_group(&project, &name, format).map_err(|error| error.inside(folder))?;
    let types = maps.entity_types(&mut registry).0;
    let end = Edit {
        line: text.lines().count() + 1,
        remove: 0,
        insert: group.placed(at, &into, &types),
    };
    change(context, folder, map, &text, vec![end], input.only_try)
}

pub fn read_group(
    project: &Project,
    name: &GroupPath,
    format: Format,
) -> Result<Group, project::Error> {
    let bytes = project.read_group(name, MAX_GROUP_BYTES)?;
    Group::read(&bytes, format).map_err(|error| in_file(name, error))
}

fn in_file(file: &str, error: MapError) -> project::Error {
    project::Error {
        file: file.into(),
        line: error.line,
        message: error.message,
        fix: error.fix,
    }
}
