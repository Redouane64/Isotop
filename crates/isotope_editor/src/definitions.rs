// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The command that describes the functions of scripts to code editors.

use commands::{Command, Context, Error};
use project::Workspace;
use schemars::JsonSchema;
use script_api::{Callable, Definitions, Function, Languages};
use serde::{Deserialize, Serialize};

pub fn commands() -> [Command; 1] {
    [Command::changes_project(
        "write-definitions",
        "Writes a file into a project that tells code editors which functions scripts can call. \
         Replaces the one from before, which nobody has to edit. docs/scripts.md explains how \
         code editors use it.",
        write_definitions,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct WhichProject {
    /// Name of the project's folder.
    folder: String,
}

#[derive(Serialize, JsonSchema)]
struct Written {
    /// One for each scripting language that has such files.
    files: Vec<String>,
}

fn write_definitions(context: &mut Context, input: WhichProject) -> Result<Written, Error> {
    let folder = input.folder;
    let (_, files) = context.get::<Workspace>()?.open_files(&folder)?;
    let dir = files.dir().map_err(Error::failed)?;
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let mut written = Vec::new();
    for Definitions { file, text } in definitions(registry.slot()) {
        let file_name = format!("{folder}/{file}");
        let result = dir.write(file, text);
        result.map_err(|error| Error::failed(format!("can't write {file_name}: {error}")))?;
        written.push(file_name);
    }
    Ok(Written { files: written })
}

fn definitions(languages: &Languages) -> Vec<Definitions> {
    let all = functions();
    let folders = all.each_ref();
    languages.definitions(&folders.map(|(folder, functions)| Callable { folder, functions }))
}

/// What the scripts in each folder of a project can call.
pub fn functions() -> [(&'static str, Vec<Function>); 3] {
    [
        ("scripts", game_scripts::functions().list().to_vec()),
        ("item-scripts", item_scripts::functions().list().to_vec()),
        ("view-scripts", view_scripts::functions().list().to_vec()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_definitions_in_the_documentation_are_up_to_date() {
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        let all = definitions(registry.slot());
        assert!(!all.is_empty());
        for Definitions { file, text } in all {
            let path = docs.join(file);
            if std::env::var_os("UPDATE_DOCS").is_some() {
                std::fs::write(&path, &text).unwrap();
            }
            let written = std::fs::read_to_string(path).unwrap_or_default();
            assert!(
                written.replace("\r\n", "\n") == text,
                "run UPDATE_DOCS=1 cargo test -p isotope_editor definitions"
            );
        }
    }
}
