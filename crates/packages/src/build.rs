// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use assets::{Folder, Name, Source};
use project::{Error, FOLDERS, ProjectSettings, SettingsFile};
use rawzip::ZipArchiveWriter;

use crate::{
    MAX_BYTES, MAX_FILE_BYTES, MAX_FILES, PACKAGE, Package, error_in, names, too_large, too_many,
};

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
    let unreadable = |error: io::Error| error_in(PACKAGE, error.kind());
    let files = Folder::open(folder).map_err(|error| error_in("project", error.kind()))?;
    let (mut names, left_out) = list(folder, script_endings)?;
    names.push(names::parse(ProjectSettings::FILE)?);
    names.sort_by(|a, b| a.as_str().cmp(b.as_str()));

    let mut bytes = Vec::new();
    let mut zip = ZipArchiveWriter::new(&mut bytes);
    for name in &names {
        let content = files.read(name, MAX_FILE_BYTES);
        let content = content.map_err(|error| error_in(name.as_str(), error))?;
        if zip.stream_offset() + content.len() as u64 > MAX_BYTES {
            return Err(too_large());
        }
        write(&mut zip, name, &content).map_err(unreadable)?;
    }
    zip.finish().map_err(|error| error_in(PACKAGE, error))?;

    // The checks are the same for everybody, so what is built can be opened.
    Package::from_bytes(&bytes, script_endings)?;
    Ok(Built { bytes, left_out })
}

fn write(zip: &mut ZipArchiveWriter<&mut Vec<u8>>, name: &Name, content: &[u8]) -> io::Result<()> {
    let (mut file, config) = zip
        .new_file(name.as_str())
        .start()
        .map_err(io::Error::other)?;
    let mut writer = config.wrap(&mut file);
    writer.write_all(content)?;
    let (_, end) = writer.finish().map_err(io::Error::other)?;
    file.finish(end).map_err(io::Error::other)?;
    Ok(())
}

/// The files that belong in the package, and the sorted paths of the others.
/// Names that start with a dot are in neither, as in the rest of the engine.
fn list(folder: &Path, script_endings: &[&str]) -> Result<(Vec<Name>, Vec<String>), Error> {
    let (mut names, mut left_out) = (Vec::new(), Vec::new());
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
            } else if names::is_content(&own, script_endings) {
                names.push(names::parse(&own)?);
            } else {
                left_out.push(own);
            }
            if names.len() > MAX_FILES {
                return Err(too_many());
            }
        }
    }
    left_out.sort();
    Ok((names, left_out))
}
