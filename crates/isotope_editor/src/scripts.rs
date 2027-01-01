// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The command that says which scripts a map uses.

use crate::maps::load_parts;
use commands::{Command, Context, Error};
use content::Maps;
use editor_api::{MapScript, map_scripts};
use map_api::{Format, Map};
use project::split_package;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Entities of one script. `count` also has the others.
const MAX_ENTITIES: usize = 50;
/// In each list. No project can have more scripts than this that work.
const MAX_FILES: usize = 200;

pub fn commands() -> [Command; 1] {
    [Command::read_only(
        "list-scripts",
        "Lists the scripts that a map uses: those that define its entities, with these \
         entities, and the view scripts that run on it. Then those that it doesn't use, and \
         those with mistakes. read-file shows any of them.",
        list_scripts,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct WhichMap {
    /// Name of the project's folder.
    folder: String,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct ScriptList {
    /// The map.
    map: String,
    /// Those that define the type of an entity in the map, sorted by type.
    scripts: Vec<UsedScript>,
    /// Those that run on this map in the game of each player.
    view_scripts: Vec<ScriptFile>,
    /// The other scripts and view scripts. Those that work can still make entities on this
    /// map if another script creates one. At most 200.
    unused: Vec<ScriptFile>,
    /// Scripts that are left out because of a mistake. At most 200.
    mistakes: Vec<Mistake>,
}

#[derive(Clone, PartialEq, Serialize, JsonSchema)]
struct ScriptFile {
    /// The file, for read-file.
    file: String,
    /// The package that it comes from, if it is not the project's own. Such a file can't
    /// be changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    package: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct UsedScript {
    #[serde(flatten)]
    file: ScriptFile,
    /// The type of entity that it defines.
    #[serde(rename = "type")]
    type_name: String,
    /// What this type does.
    description: String,
    /// How many entities of this type the map has.
    count: usize,
    /// The first 50 of them.
    entities: Vec<Entity>,
}

#[derive(Serialize, JsonSchema)]
struct Entity {
    /// Its name, if it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// Its line in the map.
    line: Option<usize>,
}

#[derive(Serialize, JsonSchema)]
struct Mistake {
    #[serde(flatten)]
    file: ScriptFile,
    /// Its line, if it is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<usize>,
    /// What is wrong.
    message: String,
}

impl ScriptFile {
    /// `file` has the name that errors and types use.
    fn new(file: &str) -> Self {
        let (package, file) = split_package(file);
        Self {
            file: file.into(),
            package: package.map(String::from),
        }
    }
}

pub fn read_map(maps: &Maps, format: Format, folder: &str, name: &str) -> Result<Map, Error> {
    let bytes = maps.read(name).map_err(|error| error.inside(folder))?;
    (format.parse)(&bytes).map_err(|error| Error::Failed {
        message: error.message,
        file: Some(format!("{folder}/{name}")),
        line: error.line,
        fix: error.fix,
    })
}

fn list_scripts(context: &Context, input: WhichMap) -> Result<ScriptList, Error> {
    let WhichMap { folder, map } = input;
    let (maps, mut registry) = load_parts(context, Some(&folder))?;
    let name = map.unwrap_or_else(|| maps.start().into());
    let format: Format = registry.take().map_err(Error::failed)?;
    let map = read_map(&maps, format, &folder, &name)?;
    let (view_scripts, view_mistakes) = view_scripts::load(&maps, Some(&name), registry.slot());
    let (types, mut mistakes) = maps.entity_types(&mut registry);
    mistakes.extend(view_mistakes);

    let used = |script: MapScript| {
        let own = script.entities.iter().map(|&i| &map.entities[i]);
        let entities = own.take(MAX_ENTITIES).map(|entity| Entity {
            name: (entity.properties.iter())
                .find(|(property, _)| property == "name")
                .map(|(_, name)| name.clone()),
            line: entity.line,
        });
        UsedScript {
            file: ScriptFile::new(script.file),
            type_name: script.entity_type.name().into(),
            description: script.entity_type.description().into(),
            count: script.entities.len(),
            entities: entities.collect(),
        }
    };
    let scripts = map_scripts(&types, &map).into_iter().map(used);
    let scripts: Vec<UsedScript> = scripts.collect();
    let view_scripts: Vec<_> = view_scripts.files().map(ScriptFile::new).collect();
    let mistakes = mistakes.into_iter().map(|error| Mistake {
        file: ScriptFile::new(&error.file),
        line: error.line,
        message: error.message,
    });
    let mistakes: Vec<Mistake> = mistakes.collect();

    let files = maps.project.as_ref().map(|project| project.text_files());
    let files = files.transpose().map_err(|error| error.inside(&folder))?;
    let files = files.unwrap_or_default().into_iter();
    let is_script = |file: &str| file.starts_with("scripts/") || file.starts_with("view-scripts/");
    let files = files.filter(|(file, _)| is_script(file));
    let files = files.map(|(file, package)| ScriptFile {
        file: file.to_string(),
        package: package.map(|package| package.to_string()),
    });
    let is_unused = |file: &ScriptFile| {
        !view_scripts.contains(file)
            && !scripts.iter().any(|script| script.file == *file)
            && !mistakes.iter().any(|mistake| mistake.file == *file)
    };
    Ok(ScriptList {
        unused: files.filter(is_unused).take(MAX_FILES).collect(),
        map: format!("{folder}/{name}"),
        scripts,
        view_scripts,
        mistakes: mistakes.into_iter().take(MAX_FILES).collect(),
    })
}
