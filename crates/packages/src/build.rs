// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::borrow::Borrow;
use std::fs;
use std::io;
use std::path::Path;

use assets::{Folder, Name, Source};
use project::{Error, FOLDERS, ProjectSettings, SettingsFile};

use crate::archive::pack;
use crate::{MAX_BYTES, MAX_FILE_BYTES, MAX_FILES, Package, error_in, names, too_many};

/// A package that was just built.
#[derive(Debug)]
pub struct Built {
    /// The same for the same content, on every system.
    pub bytes: Vec<u8>,
    /// Files in the folders of the project that the engine does not read, such as
    /// those of Blender. They are not in the package.
    pub left_out: Vec<String>,
}

/// Packs the project in `folder`. `script_endings` are those of the scripting
/// languages that the program has.
///
/// Fails if a link leads outside the project or to a folder.
pub fn build(folder: &Path, script_endings: &[&str]) -> Result<Built, Error> {
    let files = Folder::open(folder).map_err(|error| error_in("project", error.kind()))?;
    let Choice {
        mut names,
        left_out,
    } = list(folder, script_endings)?;
    names.push(names::parse(ProjectSettings::FILE)?);
    names.sort_by(|a, b| a.as_str().cmp(b.as_str()));

    let content = |name: &Name| {
        let content = files.read(name, MAX_FILE_BYTES);
        content.map_err(|error| error_in(name.as_str(), error))
    };
    let files = names.iter().map(|name| (name, content(name)));
    let bytes = pack_checked(files, script_endings)?;
    Ok(Built { bytes, left_out })
}

/// Takes the files that belong in the package from all those of a project that is not in
/// a folder on this computer. Returns their names, sorted, with that of `isotope.toml`,
/// and the sorted paths that [`Built::left_out`] would have.
pub fn choose<'a>(
    paths: impl IntoIterator<Item = &'a str>,
    script_endings: &[&str],
) -> Result<(Vec<Name>, Vec<String>), Error> {
    let mut choice = Choice::default();
    for path in paths {
        let (folder, _) = path.split_once('/').unwrap_or_default();
        if path == ProjectSettings::FILE {
            choice.names.push(names::parse(path)?);
        } else if FOLDERS.contains(&folder) && !path.split('/').any(|part| part.starts_with('.')) {
            choice.add(path.into(), script_endings)?;
        }
    }
    let Choice {
        mut names,
        mut left_out,
    } = choice;
    names.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    left_out.sort();
    Ok((names, left_out))
}

/// Packs the files that [`choose`] named. The same files give the same bytes as
/// [`build`].
pub fn build_from(
    mut files: Vec<(Name, Vec<u8>)>,
    script_endings: &[&str],
) -> Result<Vec<u8>, Error> {
    if files.len() > MAX_FILES {
        return Err(too_many(MAX_FILES));
    }
    files.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
    let files = files.into_iter().map(|(name, content)| {
        let is_allowed = content.len() <= MAX_FILE_BYTES;
        let message = format!("is larger than {MAX_FILE_BYTES} bytes");
        let too_large = || error_in(name.as_str(), message);
        let content = is_allowed.then_some(content).ok_or_else(too_large);
        (name, content)
    });
    pack_checked(files, script_endings)
}

/// The files must be sorted by name.
fn pack_checked<N: Borrow<Name>>(
    files: impl IntoIterator<Item = (N, Result<Vec<u8>, Error>)>,
    script_endings: &[&str],
) -> Result<Vec<u8>, Error> {
    let bytes = pack(files, MAX_BYTES)?;
    // The checks are the same for everybody, so what is built can be opened.
    Package::from_bytes(&bytes, script_endings)?;
    Ok(bytes)
}

/// Files in the folders of a project.
#[derive(Default)]
struct Choice {
    /// Those that belong in the package.
    names: Vec<Name>,
    /// The paths of the others.
    left_out: Vec<String>,
}

impl Choice {
    fn add(&mut self, path: String, script_endings: &[&str]) -> Result<(), Error> {
        if !names::is_content(&path, script_endings) {
            self.left_out.push(path);
            return Ok(());
        }
        self.names.push(names::parse(&path)?);
        match self.names.len() > MAX_FILES {
            true => Err(too_many(MAX_FILES)),
            false => Ok(()),
        }
    }
}

/// The files that belong in the package, and the sorted paths of the others.
/// Names that start with a dot are in neither, as in the rest of the engine.
fn list(folder: &Path, script_endings: &[&str]) -> Result<Choice, Error> {
    let mut choice = Choice::default();
    let mut folders: Vec<String> = FOLDERS.map(String::from).into();
    while let Some(path) = folders.pop() {
        let fail = |error: io::Error| error_in(&path, error.kind());
        match fs::symlink_metadata(folder.join(&path)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(fail(error)),
            Ok(found) if found.is_symlink() => {
                return Err(error_in(
                    &path,
                    "is a link to a folder, which is not followed",
                ));
            }
            Ok(_) => {}
        }
        for entry in fs::read_dir(folder.join(&path)).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let own = format!("{path}/{name}");
            let kind = entry.file_type().map_err(fail)?;
            let leads_to_folder = || fs::metadata(entry.path()).is_ok_and(|found| found.is_dir());
            if kind.is_dir() || (kind.is_symlink() && leads_to_folder()) {
                folders.push(own);
            } else {
                choice.add(own, script_endings)?;
            }
        }
    }
    choice.left_out.sort();
    Ok(choice)
}
