// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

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
    let settings = settings.to_string();
    let texts = [
        (".gitattributes", GIT_ATTRIBUTES),
        (".gitignore", GIT_IGNORE),
        ("maps/start.map", START_MAP),
        (ProjectSettings::FILE, &settings),
    ];
    let files = texts.map(|(path, text)| FolderFile {
        path,
        bytes: text.as_bytes(),
        is_executable: false,
    });
    let failed = |message: String| Error::new(&new.folder, None, message);
    let dir = Folder::open(parent).and_then(|parent| parent.dir());
    let dir = dir.map_err(|error| match error.kind() {
        ErrorKind::NotFound => failed("the folder to create it in does not exist".into()),
        _ => failed(reason(&error)),
    })?;
    write_folder(&dir, Path::new(&*new.folder), &FOLDERS, &files).map_err(|(message, fix)| {
        Error {
            fix: fix.map(String::from),
            ..failed(message)
        }
    })?;
    Ok(texts.map(|(path, _)| path).to_vec())
}

/// A file for a new folder.
pub struct FolderFile<'a> {
    /// From the new folder, with `/` after the folders in it.
    pub path: &'a str,
    pub bytes: &'a [u8],
    /// Whether people can run it. Windows knows that from the name.
    pub is_executable: bool,
}

/// Makes a folder at this place with empty `folders` and with files. Leaves nothing
/// behind if it can't finish. Fails with a message and a fix.
pub fn write_folder(
    parent: &Dir,
    place: &Path,
    folders: &[&str],
    files: &[FolderFile],
) -> Result<(), (String, Option<&'static str>)> {
    parent
        .create_dir(place)
        .map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => (
                "already exists, and is left as it is".into(),
                Some("choose another name for the folder"),
            ),
            _ => (reason(&error), None),
        })?;
    let mut made = vec![place.to_path_buf()];
    fill(parent, folders, files, &mut made).map_err(|error| {
        let reason = reason(&error);
        // One by one, so that nothing is deleted that someone else put there.
        let remove = |path: &PathBuf| {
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

/// `made` starts with the new folder. Adds everything it makes to it.
fn fill(
    parent: &Dir,
    folders: &[&str],
    files: &[FolderFile],
    made: &mut Vec<PathBuf>,
) -> io::Result<()> {
    let place = made[0].clone();
    for name in folders {
        let path = place.join(name);
        parent.create_dir(&path)?;
        made.push(path);
    }
    for file in files {
        for (end, _) in file.path.match_indices('/') {
            let folder = place.join(&file.path[..end]);
            if !made.contains(&folder) {
                parent.create_dir(&folder)?;
                made.push(folder);
            }
        }
        let path = place.join(file.path);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if file.is_executable {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o777); // Without what this person's `umask` takes away.
        }
        let mut new = parent.open_with(&path, &options)?;
        made.push(path);
        new.write_all(file.bytes)?;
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
        let twice = ["maps/a", "b", "maps/a"].map(|path| FolderFile {
            path,
            bytes: b"a",
            is_executable: false,
        });
        let dir = Folder::open(&parent).unwrap().dir().unwrap();
        let written = write_folder(&dir, Path::new(&name), &["maps", "c"], &twice);
        let (message, _) = written.unwrap_err();
        assert!(message.contains("nothing was created"), "{message}");
        assert!(!parent.join(name).exists());
    }
}
