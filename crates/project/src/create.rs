// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::Path;

use toml_edit::{DocumentMut, value};

use crate::{Error, FOLDERS, FolderName, Line, ProjectSettings, SettingsFile, reason};

const SETTINGS: &str = include_str!("../starter/isotope.toml");
const START_MAP: &str = include_str!("../starter/start.map");
/// Lets everybody keep the line ends of their own system.
const GIT_ATTRIBUTES: &str = "* text=auto\n";
const GIT_IGNORE: &str = "\
# Written by Isotope while it runs.
/logs/
# Blender's backups.
*.blend1
";

pub struct NewProject {
    pub folder: FolderName,
    pub name: Line,
    pub author: Line,
    pub license: Line,
}

/// Creates a project that is ready to play, in a new folder inside `parent`.
/// Fails if anything already has that name. Returns the files it wrote.
pub fn create(parent: &Path, new: &NewProject) -> Result<Vec<&'static str>, Error> {
    let mut settings: DocumentMut = SETTINGS.parse().expect("the starter settings are valid");
    settings["name"] = value(&*new.name);
    settings["author"] = value(&*new.author);
    settings["license"] = value(&*new.license);

    let folder = parent.join(&*new.folder);
    fs::create_dir(&folder).map_err(|error| {
        let message = match error.kind() {
            ErrorKind::AlreadyExists => "already exists, and is left as it is".into(),
            ErrorKind::NotFound => "the folder to create it in does not exist".into(),
            _ => reason(&error),
        };
        Error::new(&new.folder, None, message)
    })?;

    // The settings come last: without them, a half-written folder is no project.
    let files = [
        (".gitattributes", GIT_ATTRIBUTES),
        (".gitignore", GIT_IGNORE),
        ("maps/start.map", START_MAP),
        (ProjectSettings::FILE, &settings.to_string()),
    ];
    let write = || {
        for name in FOLDERS {
            fs::create_dir(folder.join(name))?;
        }
        for (path, text) in files {
            File::create_new(folder.join(path))?.write_all(text.as_bytes())?;
        }
        Ok(())
    };
    write().map_err(|error| {
        let reason = reason(&error);
        let message = format!("only part of the project was written ({reason}); delete the folder");
        Error::new(&new.folder, None, message)
    })?;
    Ok(files.map(|(path, _)| path).to_vec())
}
