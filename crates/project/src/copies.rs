// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Copies files from one project of a workspace into another, and whole projects.
//!
//! Everything is read before anything is written, so the limits hold for what is kept
//! in memory.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use assets::{EntryKind, Folder, Name, Source};
use cap_std::fs::Dir;
use toml_edit::{DocumentMut, value};

use crate::commands::field;
use crate::create::{FolderFile, write_folder};
use crate::private::{Writer, make_folder};
use crate::{Error, FolderName, Line, ProjectSettings, SettingsFile, Workspace, in_file, reason};

/// Files in one copy.
pub const MAX_COPIED_FILES: usize = 2000;
/// Bytes of all files in one copy together.
pub const MAX_COPIED_BYTES: usize = 256 << 20;
/// Folders inside each other, counting the one that was named.
const MAX_DEPTH: usize = 8;
/// What belongs to one copy of a project, besides the files whose names start with a dot.
const NOT_COPIED: [&str; 2] = ["logs", "server.key"];
/// The only files of a whole project whose names start with a dot and that come along.
const GIT_FILES: [&str; 2] = [".gitattributes", ".gitignore"];

/// A file that [`Workspace::copy_files`] wrote.
pub struct CopiedFile {
    /// From the folder of the project.
    pub file: String,
    /// Whether there was one with this name before.
    pub replaced: bool,
}

/// What a copy takes along, with the names from the folder of the project.
#[derive(Default)]
struct Found {
    files: Vec<(String, Vec<u8>)>,
    bytes: usize,
}

impl Found {
    /// Reads a file, or all files in a folder. Those whose names start with a dot are
    /// left out. A link is only followed to a place inside the project.
    fn add(&mut self, source: &Folder, path: &str) -> Result<(), Error> {
        let fail = |path: &str, message: String| Error::new(path, None, message);
        let dir = source.dir().map_err(|error| fail(path, reason(&error)))?;
        let mut paths = vec![(path.to_owned(), 1)];
        while let Some((path, depth)) = paths.pop() {
            let name = Name::new(&path).map_err(|error| in_file(&path, error))?;
            let place = source.find(&path).map_err(|error| in_file(&path, error))?;
            if !dir.is_dir(&place) {
                self.read(&path, |max| source.read(&name, max))?;
                continue;
            }
            if depth > MAX_DEPTH {
                let message = format!("is more than {MAX_DEPTH} folders deep");
                return Err(fail(&path, message));
            }
            let entries = source.list(&name, MAX_COPIED_FILES);
            for entry in entries.map_err(|error| in_file(&path, error))? {
                let inside = format!("{path}/{}", entry.name);
                match entry.kind {
                    EntryKind::File | EntryKind::Folder => paths.push((inside, depth + 1)),
                    EntryKind::Other => {
                        let message = "is no file or folder, or a link that leads nowhere";
                        return Err(fail(&inside, message.into()));
                    }
                }
            }
        }
        Ok(())
    }

    /// `read` gets the bytes that are left.
    fn read(
        &mut self,
        path: &str,
        read: impl FnOnce(usize) -> Result<Vec<u8>, assets::Error>,
    ) -> Result<(), Error> {
        let too_much = |what: String| {
            Error::new(
                path,
                None,
                format!("would make the copy larger than {what}"),
            )
            .with_fix("copy less at once")
        };
        if self.files.len() == MAX_COPIED_FILES {
            return Err(too_much(format!("{MAX_COPIED_FILES} files")));
        }
        let left = MAX_COPIED_BYTES - self.bytes;
        let bytes = read(left).map_err(|error| match error {
            error if error == assets::too_large(left) => {
                too_much(format!("{} MiB", MAX_COPIED_BYTES >> 20))
            }
            error => in_file(path, error),
        })?;
        self.bytes += bytes.len();
        self.files.push((path.into(), bytes));
        Ok(())
    }

    /// Sorted by name, each once.
    fn files(mut self) -> Vec<(String, Vec<u8>)> {
        self.files.sort_by(|a, b| a.0.cmp(&b.0));
        self.files.dedup_by(|a, b| a.0 == b.0);
        self.files
    }
}

impl Workspace {
    /// Copies files, or folders with all that is in them, from the project `from` into
    /// the project `folder`, under the same names. Checks everything before it writes the
    /// first file. Without `replace`, it fails if one of the files is there already.
    ///
    /// This is the only way to read another project than the one that commands may reach.
    /// It reads nothing that belongs to one copy of that project, such as the key of its
    /// server.
    pub fn copy_files(
        &self,
        from: &str,
        folder: &str,
        paths: &[String],
        replace: bool,
    ) -> Result<Vec<CopiedFile>, commands::Error> {
        let files = self.find_project(folder)?;
        let source = self.find_source(&field("from", from)?)?;
        if source.path() == files.path() {
            let fix = "copy-file makes a copy inside one project";
            return Err(Error::new(from, None, "is the project to copy into")
                .with_fix(fix)
                .into());
        }
        let mut found = Found::default();
        for path in paths {
            let kept = if path == ProjectSettings::FILE {
                Some(("makes that project what it is", "use copy-project"))
            } else if NOT_COPIED.contains(&path.split('/').next().unwrap_or_default()) {
                Some((
                    "belongs to that copy of the project",
                    "leave it where it is",
                ))
            } else {
                None
            };
            if let Some((message, fix)) = kept {
                let error = Error::new(path, None, message).with_fix(fix);
                return Err(error.inside(from).into());
            }
            let added = found.add(&source, path);
            added.map_err(|error| error.inside(from))?;
        }
        let found = found.files();

        let fail = |path: &str, message: String| Error::new(path, None, message).inside(folder);
        let writer = Writer::new(&files).map_err(|message| fail("", message))?;
        let mut copied = Vec::new();
        for (path, _) in &found {
            let replaced = is_there(&writer.dir, path).map_err(|message| fail(path, message))?;
            if replaced && !replace {
                let fix = "give replace to overwrite it, or leave it out of files";
                let error = fail(path, "already exists, and is left as it is".into());
                return Err(error.with_fix(fix).into());
            }
            copied.push(CopiedFile {
                file: path.clone(),
                replaced,
            });
        }
        let mut made = Vec::new();
        let written = found
            .iter()
            .zip(&copied)
            .try_for_each(|((path, bytes), copied)| {
                let written = write(&writer, path, bytes, copied.replaced, &mut made);
                written.map_err(|message| fail(path, message))
            });
        if let Err(error) = written {
            // One by one, so that nothing is deleted that someone else put there.
            for place in made.iter().rev() {
                let dir = &writer.dir;
                let _ = dir.remove_file(place).or_else(|_| dir.remove_dir(place));
            }
            return Err(error.into());
        }
        Ok(copied)
    }

    /// Makes a new project `folder` with the files of the project `from`, all of them or
    /// nothing, and with another name for the game if one is given. Leaves out what belongs
    /// to one copy of a project: its logs, the key of its server, the versions for undo,
    /// and other files whose names start with a dot. Returns the files it wrote.
    pub fn copy_project(
        &self,
        from: &str,
        folder: &str,
        name: Option<&str>,
    ) -> Result<Vec<String>, commands::Error> {
        let new: FolderName = field("folder", folder)?;
        let name: Option<Line> = name.map(|name| field("name", name)).transpose()?;
        self.folder_of(&new)?;
        let source = self.find_project(from)?;
        let failed = |message: String| Error::new(from, None, message);
        let dir = source.dir().map_err(|error| failed(reason(&error)))?;
        let entries = dir.entries().map_err(|error| failed(reason(&error)))?;
        let mut found = Found::default();
        for entry in entries {
            let entry = entry.map_err(|error| failed(reason(&error)))?;
            let entry = entry.file_name();
            let Some(entry) = entry.to_str() else {
                return Err(failed("has a file with a name that is no text".into()).into());
            };
            let added = if GIT_FILES.contains(&entry) {
                found.read(entry, |max| source.read_path(entry, max))
            } else if entry.starts_with('.') || NOT_COPIED.contains(&entry) {
                Ok(())
            } else {
                found.add(&source, entry)
            };
            added.map_err(|error| error.inside(from))?;
        }
        let mut found = found.files();
        if let Some(name) = name {
            let settings = found
                .iter_mut()
                .find(|(file, _)| file == ProjectSettings::FILE);
            if let Some((file, bytes)) = settings {
                let text = String::from_utf8_lossy(bytes);
                let mut text: DocumentMut = text.parse().map_err(|_| {
                    Error::new(file, None, "can't be read, so the game can't get a name")
                        .with_fix("correct it first: check-project says what is wrong")
                        .inside(from)
                })?;
                text["name"] = value(&*name);
                *bytes = text.to_string().into_bytes();
            }
        }

        let files = found.iter().map(|(path, bytes)| FolderFile {
            path,
            bytes,
            is_executable: false,
        });
        let files: Vec<_> = files.collect();
        let parent = Folder::open(&self.folder).and_then(|parent| parent.dir());
        let parent = parent.map_err(|error| Error::new(&new, None, reason(&error)))?;
        let written = write_folder(&parent, Path::new(&*new), &[], &files);
        written.map_err(|(message, fix)| Error {
            fix: fix.map(String::from),
            ..Error::new(&new, None, message)
        })?;
        Ok(found.into_iter().map(|(path, _)| path).collect())
    }
}

/// Whether a project has this file. Fails if something else is in the way: a link, a
/// folder with its name, or a file with the name of one of its folders.
fn is_there(project: &Dir, path: &str) -> Result<bool, String> {
    let mut place = PathBuf::new();
    let parts = path.split('/').count();
    for (i, part) in path.split('/').enumerate() {
        place.push(part);
        let is_file = i + 1 == parts;
        match project.symlink_metadata(&place) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(reason(&error)),
            Ok(found) if is_file && found.is_file() => return Ok(true),
            Ok(found) if !is_file && found.is_dir() => {}
            Ok(_) => {
                let place = place.display();
                return Err(format!(
                    "can't be written, because {place} is something else"
                ));
            }
        }
    }
    Ok(false)
}

/// Adds the folders and the file that were not there to `made`.
fn write(
    writer: &Writer,
    path: &str,
    bytes: &[u8],
    replaces: bool,
    made: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for (end, _) in path.match_indices('/') {
        let folder = &path[..end];
        if writer.dir.symlink_metadata(folder).is_err() {
            made.push(folder.into());
        }
        make_folder(&writer.dir, folder)?;
    }
    if !replaces {
        made.push(path.into());
    }
    writer.write(path.as_ref(), bytes)
}
