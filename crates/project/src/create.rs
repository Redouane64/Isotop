// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::io::{self, ErrorKind, Write};
use std::path::Path;

use assets::Folder;
use cap_std::fs::{Dir, OpenOptions};
use toml_edit::{DocumentMut, value};

use crate::{Error, FOLDERS, FolderName, Line, ProjectSettings, SettingsFile, reason};

const SETTINGS: &str = include_str!("../starter/isotope.toml");
const START_MAP: &str = include_str!("../starter/start.map");
/// Lets everybody keep the line ends of their own system.
const GIT_ATTRIBUTES: &str = "* text=auto\n";
const GIT_IGNORE: &str = "\
# Written by Isotope while it runs.
/logs/
# The secret key of a server that was started here.
server.key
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
/// Fails if anything already has that name, and leaves nothing behind if it
/// can't finish. Returns the files it wrote.
pub fn create(parent: &Path, new: &NewProject) -> Result<Vec<&'static str>, Error> {
    let mut settings: DocumentMut = SETTINGS.parse().expect("the starter settings are valid");
    settings["name"] = value(&*new.name);
    settings["author"] = value(&*new.author);
    settings["license"] = value(&*new.license);
    settings["engine"] = value(env!("CARGO_PKG_VERSION"));

    // The settings come last: without them, a half-written folder is no project.
    let files = [
        (".gitattributes", GIT_ATTRIBUTES),
        (".gitignore", GIT_IGNORE),
        ("maps/start.map", START_MAP),
        (ProjectSettings::FILE, &settings.to_string()),
    ];
    write_folder(parent, &new.folder, &files).map_err(|(message, fix)| Error {
        fix: fix.map(String::from),
        ..Error::new(&new.folder, None, message)
    })?;
    Ok(files.map(|(path, _)| path).to_vec())
}

/// Fails with a message and a fix.
fn write_folder(
    parent: &Path,
    folder: &str,
    files: &[(&str, &str)],
) -> Result<(), (String, Option<&'static str>)> {
    let parent = Folder::open(parent).and_then(|parent| parent.dir());
    let created = parent.and_then(|parent| {
        parent.create_dir(folder)?;
        Ok(parent)
    });
    let parent = created.map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => (
            "already exists, and is left as it is".into(),
            Some("choose another name for the folder"),
        ),
        ErrorKind::NotFound => ("the folder to create it in does not exist".into(), None),
        _ => (reason(&error), None),
    })?;
    let mut made = vec![folder.to_string()];
    fill(&parent, folder, files, &mut made).map_err(|error| {
        let reason = reason(&error);
        // One by one, so that nothing is deleted that someone else put there.
        let remove = |path: &String| {
            parent
                .remove_file(path)
                .or_else(|_| parent.remove_dir(path))
        };
        match made.iter().rev().try_for_each(remove) {
            Ok(()) => (
                format!("could not be written ({reason}), so nothing was created"),
                None,
            ),
            Err(_) => (
                format!("only part of it was written ({reason})"),
                Some("delete the folder"),
            ),
        }
    })
}

/// Adds everything it makes to `made`.
fn fill(
    parent: &Dir,
    folder: &str,
    files: &[(&str, &str)],
    made: &mut Vec<String>,
) -> io::Result<()> {
    for name in FOLDERS {
        let path = format!("{folder}/{name}");
        parent.create_dir(&path)?;
        made.push(path);
    }
    for (name, text) in files {
        let path = format!("{folder}/{name}");
        let mut options = OpenOptions::new();
        let options = options.write(true).create_new(true);
        let mut file = parent.open_with(&path, options)?;
        made.push(path);
        file.write_all(text.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_leaves_nothing_behind() {
        let name = format!("isotope-half-written-{}", std::process::id());
        let parent = std::env::temp_dir();
        let twice = [("maps/a", "a"), ("b", "b"), ("maps/a", "a")];
        let (message, _) = write_folder(&parent, &name, &twice).unwrap_err();
        assert!(message.contains("nothing was created"), "{message}");
        assert!(!parent.join(name).exists());
    }
}
