// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that copy files from another project of the workspace, and whole projects.

use commands::{Command, Context, Error};
use project::{Warning, Workspace};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::command_line::wrong;
use crate::files::{MAX_WARNINGS, mistakes, warnings};

/// Names in one call. A folder counts once, whatever is in it.
const MAX_NAMES: usize = 100;

pub fn commands() -> [Command; 2] {
    [
        Command::changes_project(
            "copy-from-project",
            "Copies files, or folders with all that is in them, from another project beside \
             this one into this project, under the same names: such as a menu and its scripts. \
             Either copies all or nothing. Replaces a file only with replace, and then \
             nothing brings the old one back. Follows no links, and leaves out logs, \
             names that start with a dot, and the key, bans and settings of a server. \
             At most 2000 files and 256 MiB.",
            copy_from_project,
        ),
        Command::changes_project(
            "copy-project",
            "Makes a new project with all files of another one beside it, without its logs, \
             its versions for undo, its links, and the key, bans and settings of a server. \
             Never changes an existing folder. At most 2000 files and 256 MiB.",
            copy_project,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct CopyFromProject {
    /// Name of the folder of the project that gets the files.
    folder: String,
    /// Name of the folder of the project that has them. It stays as it is.
    from: String,
    /// The files and folders in that project, such as menus/chat.toml or view-scripts.
    /// Not isotope.toml, logs, links, names that start with a dot, or server.key,
    /// bans.toml and server.toml. In a folder, those are left out.
    #[schemars(length(min = 1, max = 100))]
    files: Vec<String>,
    /// Whether to replace files that this project has already. Otherwise they stop
    /// the copy.
    #[serde(default)]
    replace: bool,
}

#[derive(Serialize, JsonSchema)]
struct CopiedFiles {
    /// The files that this project has now, sorted by name.
    files: Vec<CopiedFile>,
    /// First what was left out of the folders and why, such as a link. Then what does
    /// not work with the files yet, such as names of files that were not copied.
    /// At most 20.
    warnings: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct CopiedFile {
    /// The file.
    file: String,
    /// Whether it took the place of one that was there.
    replaced: bool,
}

fn copy_from_project(context: &mut Context, input: CopyFromProject) -> Result<CopiedFiles, Error> {
    let CopyFromProject {
        folder,
        from,
        files,
        replace,
    } = input;
    if !(1..=MAX_NAMES).contains(&files.len()) {
        let expected = format!("1 to {MAX_NAMES} names");
        return Err(wrong("files", &expected, &files.len().to_string()));
    }
    let workspace = context.get::<Workspace>()?;
    let before = mistakes(workspace, &folder, workspace.open(&folder))?;
    let (copied, left) = workspace.copy_files(&from, &folder, &files, replace)?;
    let after = mistakes(workspace, &folder, workspace.open(&folder))?;
    let copied = copied.into_iter().map(|copied| CopiedFile {
        file: format!("{folder}/{}", copied.file),
        replaced: copied.replaced,
    });
    let left = left.into_iter().map(Warning::from);
    let warnings = left.chain(warnings(&folder, &[], &before, after));
    Ok(CopiedFiles {
        files: copied.collect(),
        warnings: warnings.take(MAX_WARNINGS).collect(),
    })
}

#[derive(Deserialize, JsonSchema)]
struct CopyProject {
    /// Name of the new folder.
    folder: String,
    /// Name of the folder of the project to copy. It stays as it is.
    from: String,
    /// Name of the new game. That of the other one unless given.
    #[serde(default)]
    name: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct CopiedProject {
    /// The files in the new folder, sorted by name.
    files: Vec<String>,
    /// What was left out and why, such as a link or the key of a server. Not the logs
    /// and the names that start with a dot. At most 20.
    warnings: Vec<Warning>,
}

fn copy_project(context: &mut Context, input: CopyProject) -> Result<CopiedProject, Error> {
    let workspace = context.get::<Workspace>()?;
    let name = input.name.as_deref();
    let (files, left) = workspace.copy_project(&input.from, &input.folder, name)?;
    let warnings = left.into_iter().map(Warning::from);
    Ok(CopiedProject {
        files,
        warnings: warnings.take(MAX_WARNINGS).collect(),
    })
}
