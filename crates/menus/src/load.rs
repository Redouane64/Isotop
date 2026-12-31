// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeMap;

use assets::{Name, Source};
use project::{Error, MAX_SETTINGS_BYTES, Project, ShortName};

use crate::Menu;

const FOLDER: &str = "menus";
/// Files in the folder.
const MAX_MENUS: usize = 256;

/// All menus of a project, by name, without the folder and the ending. One with a mistake
/// is left out, which the errors and the log explain.
pub fn load(project: Option<&Project>) -> (BTreeMap<String, Menu>, Vec<Error>) {
    let (mut menus, mut errors) = (BTreeMap::new(), Vec::new());
    let Some(project) = project else {
        return (menus, errors);
    };
    let mistake = |file: &str, message: String| Error {
        file: file.into(),
        line: None,
        message,
        fix: None,
    };
    let files = project.names_in(FOLDER, MAX_MENUS).unwrap_or_else(|why| {
        errors.push(mistake(FOLDER, why));
        Vec::new()
    });
    for file in files.iter().filter(|file| file.ends_with(".toml")) {
        match read(project, file) {
            Ok((name, menu)) => {
                menus.insert(name, menu);
            }
            Err(error) => errors.push(Error {
                file: file.clone(),
                ..error
            }),
        }
    }
    for Error {
        file,
        line,
        message,
        ..
    } in &errors
    {
        tracing::warn!(menu = file, line, error = message, "left out a menu");
    }
    (menus, errors)
}

fn read(project: &Project, file: &str) -> Result<(String, Menu), Error> {
    let mistake = |message: String| Error {
        file: String::new(),
        line: None,
        message,
        fix: None,
    };
    let (_, name) = file.rsplit_once('/').unwrap_or_default();
    let name = name.strip_suffix(".toml").and_then(ShortName::new);
    let name = name.ok_or_else(|| {
        mistake(format!(
            "nothing can open it, because the name of a menu is {}",
            ShortName::EXPECTED
        ))
    })?;
    let bytes = Name::new(file).and_then(|name| project.files().read(&name, MAX_SETTINGS_BYTES));
    let bytes = bytes.map_err(|error| mistake(error.to_string()))?;
    Ok((name.to_string(), Menu::read(&bytes)?))
}
