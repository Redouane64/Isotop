// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::path::PathBuf;

use commands::{Command, Context, Error, Problem};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::values::{Checked, Rule};
use crate::{FolderName, NewProject, create, open};

/// What the commands work on. The program puts one in the [`Context`].
pub struct Workspace {
    /// Commands reach the projects directly inside this folder, and no others.
    pub folder: PathBuf,
    /// Names of the modules built into the program.
    pub modules: Vec<&'static str>,
}

/// `create-project` and `check-project`.
pub fn commands() -> [Command; 2] {
    [
        Command::changes_project(
            "create-project",
            "Creates a project with a map to walk around in. Never changes an existing folder.",
            create_project,
        ),
        Command::read_only(
            "check-project",
            "Checks a project's settings and folders, and that its start map exists.",
            check_project,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct Create {
    /// Name of the new folder.
    folder: String,
    /// Who makes the game, as players will see it.
    author: String,
    /// Name of the game. The name of the folder unless given.
    #[serde(default)]
    name: Option<String>,
    /// What others may do with the project, such as MIT or CC-BY-4.0. Unless
    /// given, others may not reuse it.
    #[serde(default = "all_rights_reserved")]
    license: String,
}

fn all_rights_reserved() -> String {
    "All rights reserved".into()
}

#[derive(Serialize, JsonSchema)]
struct Created {
    /// The files in the new folder.
    files: Vec<&'static str>,
    /// The license that the project now has.
    license: String,
}

#[derive(Deserialize, JsonSchema)]
struct Check {
    /// Name of the project's folder.
    folder: String,
}

/// What a valid project says about itself.
#[derive(Serialize, JsonSchema)]
struct Summary {
    /// Name of the game.
    name: String,
    /// Version of the game.
    version: String,
    /// Who makes it.
    author: String,
    /// What others may do with it.
    license: String,
    /// The map that opens first.
    start_map: String,
}

fn create_project(context: &mut Context, input: Create) -> Result<Created, Error> {
    let workspace = context.get::<Workspace>()?;
    let name = input.name.as_ref().unwrap_or(&input.folder);
    let new = NewProject {
        folder: field("folder", &input.folder)?,
        name: field("name", name)?,
        author: field("author", &input.author)?,
        license: field("license", &input.license)?,
    };
    let files = create(&workspace.folder, &new).map_err(Error::failed)?;
    let license = input.license;
    Ok(Created { files, license })
}

fn check_project(context: &Context, input: Check) -> Result<Summary, Error> {
    let workspace = context.get::<Workspace>()?;
    let folder: FolderName = field("folder", &input.folder)?;
    let path = workspace.folder.join(&*folder);
    if path.is_symlink() {
        return Err(Error::failed(format!("{}: is a link", &*folder)));
    }
    let project = open(&path, &workspace.modules)
        .and_then(|project| project.read_start_map().map(|_| project.settings))
        .map_err(Error::failed)?;
    Ok(Summary {
        name: project.name.to_string(),
        version: project.version.to_string(),
        author: project.author.to_string(),
        license: project.license.to_string(),
        start_map: project.start_map.get_ref().to_string(),
    })
}

fn field<R: Rule>(name: &str, text: &str) -> Result<Checked<R>, Error> {
    Checked::new(text).ok_or_else(|| Error::InvalidInput {
        problems: vec![Problem {
            field: name.into(),
            expected: R::EXPECTED.into(),
            found: format!("{:?}", text.chars().take(60).collect::<String>()),
        }],
    })
}
