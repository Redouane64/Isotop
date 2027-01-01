// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use commands::{Command, Context, Error, Problem};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::values::{Checked, Rule};
use crate::{NewProject, Workspace, create};

/// `list-projects`, `create-project` and `check-project`.
pub fn commands() -> [Command; 3] {
    [
        Command::read_only(
            "list-projects",
            "Lists the folders of the projects that commands can reach.",
            |context, _: ListProjects| {
                let projects = context.get::<Workspace>()?.projects()?;
                Ok(Projects { projects })
            },
        ),
        Command::changes_project(
            "create-project",
            "Creates a project with a map to walk around in. Never changes an existing folder.",
            create_project,
        ),
        Command::read_only(
            "check-project",
            "Checks a project's settings and folders, and that its start map exists. Warns about \
             files that can't be read, scripts with mistakes or wrong names, names that differ \
             from the file in upper and lower case, Blender files whose models are missing or old, \
             and characters in the texts of menus, translations and scripts that no font has.",
            check_project,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct ListProjects {}

#[derive(Serialize, JsonSchema)]
struct Projects {
    /// Names of their folders.
    projects: Vec<String>,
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
    /// Mistakes that don't stop the project from opening.
    warnings: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
pub struct Warning {
    /// The map, a script, or another file such as a material.
    pub file: String,
    /// Line in the file, if it is known.
    pub line: Option<usize>,
    /// What is wrong.
    pub message: String,
    /// What to do about it, if that is known.
    pub fix: Option<String>,
}

impl From<crate::Error> for Warning {
    fn from(error: crate::Error) -> Self {
        Self {
            file: error.file,
            line: error.line,
            message: error.message,
            fix: error.fix,
        }
    }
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
    workspace.folder_of(&new.folder)?;
    let files = create(&workspace.folder, &new)?;
    let license = input.license;
    Ok(Created { files, license })
}

fn check_project(context: &Context, input: Check) -> Result<Summary, Error> {
    let workspace = context.get::<Workspace>()?;
    let project = workspace.open(&input.folder)?;
    project
        .read_start_map()
        .map_err(|error| error.inside(&input.folder))?;
    let settings = project.settings.clone();
    let warnings = workspace.mistakes(&input.folder, project)?.into_iter();
    let warnings = warnings.map(|error| error.inside(&input.folder).into());
    Ok(Summary {
        name: settings.name.to_string(),
        version: settings.version.to_string(),
        author: settings.author.to_string(),
        license: settings.license.to_string(),
        start_map: settings.start_map.get_ref().to_string(),
        warnings: warnings.collect(),
    })
}

pub fn field<R: Rule>(name: &str, text: &str) -> Result<Checked<R>, Error> {
    Checked::new(text).ok_or_else(|| Error::InvalidInput {
        problems: vec![Problem {
            field: name.into(),
            expected: R::EXPECTED.into(),
            found: format!("{:?}", text.chars().take(60).collect::<String>()),
        }],
    })
}
