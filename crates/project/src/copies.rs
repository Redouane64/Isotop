// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Copies files from one project of a workspace into another, and whole projects.
//!
//! Everything is read before anything is written, so the limits hold for what is kept
//! in memory.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use assets::{Folder, Name, Source};
use cap_std::fs::Dir;
use toml_edit::{DocumentMut, value};

use crate::commands::field;
use crate::create::{FolderFile, write_folder};
use crate::private::{Writer, make_folder};
use crate::settings::MAX_BYTES as MAX_SETTINGS_BYTES;
use crate::{Error, FolderName, Line, ProjectSettings, SettingsFile, Workspace, in_file, reason};

/// Files in one copy.
pub const MAX_COPIED_FILES: usize = 2000;
/// Bytes of all files in one copy together.
pub const MAX_COPIED_BYTES: usize = 256 << 20;
/// Folders inside each other, counting the one that was named.
const MAX_DEPTH: usize = 8;
const NO_TEXT: &str = "has a name that is no text";
/// The folder directly in a project that belongs to one copy of it.
const LOGS: &str = "logs";
/// Files that hold the secrets of a server, wherever its `key-folder` is: its key, the
/// addresses that it bans, and its settings, which can have passwords.
const SECRETS: [&str; 3] = ["server.key", "bans.toml", "server.toml"];
/// The only files of a whole project whose names start with a dot and that come along.
const GIT_FILES: [&str; 2] = [".gitattributes", ".gitignore"];

/// Why no copy takes this file or folder out of its project, if that is so. This is the
/// whole list, and `docs/commands.md` repeats it. Some systems find files whatever the
/// case of their letters is.
fn kept(path: &str) -> Option<&'static str> {
    let mut parts = path.split('/');
    let first = parts.clone().next().unwrap_or_default();
    if first.eq_ignore_ascii_case(LOGS) {
        return Some("belongs to that copy of the project");
    }
    parts.find_map(|part| {
        if part.starts_with('.') {
            Some("has a name that starts with a dot, which belongs to that copy of the project")
        } else if SECRETS.iter().any(|name| part.eq_ignore_ascii_case(name)) {
            Some("can hold secrets of a server")
        } else {
            None
        }
    })
}

/// Whether a copy may read this, and whether it is a folder. Looks at the place itself
/// and at every folder on the way, and follows no link: it could lead to what [`kept`]
/// refuses.
fn usable(dir: &Dir, path: &str) -> Result<(Name, bool), Error> {
    let fail = |message: String| Error::new(path, None, message);
    let name = Name::new(path).map_err(|error| in_file(path, error))?;
    if let Some(message) = kept(path) {
        return Err(fail(message.into()).with_fix("leave it where it is"));
    }
    let mut is_folder = true;
    for (end, _) in path.match_indices('/').chain([(path.len(), "")]) {
        let found = dir.symlink_metadata(&path[..end]);
        let found = found.map_err(|error| fail(reason(&error)))?;
        if found.is_symlink() {
            let message = "is a link, or in a folder that is one, and links are not followed";
            return Err(fail(message.into()));
        }
        if !found.is_dir() && !found.is_file() {
            return Err(fail("is no file or folder".into()));
        }
        is_folder = found.is_dir();
    }
    Ok((name, is_folder))
}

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
    /// What was in a folder and is not copied, and why.
    left: Vec<Error>,
}

impl Found {
    /// Reads a file, or all files in a folder. Never follows a link, and never reads
    /// what [`kept`] names. What was asked for by name must be fine. Inside a folder,
    /// other things are left out: silently if their names start with a dot, and with a
    /// line in `left` otherwise.
    fn add(&mut self, source: &Folder, asked: &str, by_name: bool) -> Result<(), Error> {
        let fail = |path: &str, message: String| Error::new(path, None, message);
        let dir = source.dir().map_err(|error| fail(asked, reason(&error)))?;
        let mut paths = vec![(asked.to_owned(), 1)];
        while let Some((path, depth)) = paths.pop() {
            let (name, is_folder) = match usable(&dir, &path) {
                Ok(found) => found,
                Err(error) if by_name && depth == 1 => return Err(error),
                Err(error) => {
                    self.left.push(error);
                    continue;
                }
            };
            if !is_folder {
                self.read(&path, |max| source.read(&name, max))?;
                continue;
            }
            if depth > MAX_DEPTH {
                let message = format!("is more than {MAX_DEPTH} folders deep");
                return Err(fail(&path, message));
            }
            let entries = dir.read_dir(&path);
            let mut inside = 0;
            for entry in entries.map_err(|error| fail(&path, reason(&error)))? {
                let entry = entry.map_err(|error| fail(&path, reason(&error)))?;
                let entry = entry.file_name();
                let Some(entry) = entry.to_str() else {
                    let inside = format!("{path}/{}", entry.to_string_lossy());
                    self.left.push(fail(&inside, NO_TEXT.into()));
                    continue;
                };
                if entry.starts_with('.') {
                    continue;
                }
                inside += 1;
                if inside > MAX_COPIED_FILES {
                    let message = format!("has more than {MAX_COPIED_FILES} files");
                    return Err(fail(&path, message).with_fix("copy less at once"));
                }
                paths.push((format!("{path}/{entry}"), depth + 1));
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

    /// The files and what was left out, with `from` before its name. Sorted by name,
    /// each once.
    fn finish(mut self, from: &str) -> (Vec<(String, Vec<u8>)>, Vec<Error>) {
        self.files.sort_by(|a, b| a.0.cmp(&b.0));
        self.files.dedup_by(|a, b| a.0 == b.0);
        self.left.sort_by(|a, b| a.file.cmp(&b.file));
        self.left.dedup_by(|a, b| a.file == b.file);
        let left = self.left.into_iter().map(|error| error.inside(from));
        (self.files, left.collect())
    }
}

impl Workspace {
    /// Copies files, or folders with all that is in them, from the project `from` into
    /// the project `folder`, under the same names. Checks everything before it writes the
    /// first file. Without `replace`, it fails if one of the files is there already.
    ///
    /// If it fails while it writes, it removes the new files and gives the replaced ones
    /// their old contents back. Also returns what it left out of the folders, and why.
    ///
    /// This is the only way to read another project than the one that commands may reach.
    /// It follows no link there, and reads nothing that belongs to one copy of that
    /// project or holds secrets of its server.
    pub fn copy_files(
        &self,
        from: &str,
        folder: &str,
        paths: &[String],
        replace: bool,
    ) -> Result<(Vec<CopiedFile>, Vec<Error>), commands::Error> {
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
            if path == ProjectSettings::FILE {
                let error = Error::new(path, None, "makes that project what it is");
                return Err(error.with_fix("use copy-project").inside(from).into());
            }
            let added = found.add(&source, path, true);
            added.map_err(|error| error.inside(from))?;
        }
        let (found, left) = found.finish(from);

        let fail = |path: &str, message: String| Error::new(path, None, message).inside(folder);
        let writer = Writer::new(&files).map_err(|message| fail("", message))?;
        let mut copied = Vec::new();
        let mut new = Vec::new();
        let mut old_bytes = 0;
        for (path, bytes) in &found {
            let replaced = is_there(&writer.dir, path).map_err(|message| fail(path, message))?;
            if replaced && !replace {
                let fix = "give replace to overwrite it, or leave it out of files";
                let error = fail(path, "already exists, and is left as it is".into());
                return Err(error.with_fix(fix).into());
            }
            let max = MAX_COPIED_BYTES - old_bytes;
            let old = replaced.then(|| files.read_path(path, max)).transpose();
            let old = old.map_err(|error| match error {
                error if error == assets::too_large(max) => {
                    let message = format!(
                        "can't be replaced: the files to replace are larger than {} MiB",
                        MAX_COPIED_BYTES >> 20
                    );
                    fail(path, message).with_fix("copy less at once")
                }
                error => in_file(path, error).inside(folder),
            })?;
            old_bytes += old.as_ref().map_or(0, Vec::len);
            new.push(NewFile { path, bytes, old });
            copied.push(CopiedFile {
                file: path.clone(),
                replaced,
            });
        }
        let written = write_all(&writer.dir, &new, |place, bytes| writer.write(place, bytes));
        written.map_err(|(path, message)| fail(path, message))?;
        Ok((copied, left))
    }

    /// Makes a new project `folder` with the files of the project `from`, all of them or
    /// nothing, and with another name for the game if one is given. Leaves out what belongs
    /// to one copy of a project: its logs, the versions for undo, and other files whose
    /// names start with a dot. Returns the files it wrote, and what else it left out and
    /// why, such as links and the secrets of a server.
    pub fn copy_project(
        &self,
        from: &str,
        folder: &str,
        name: Option<&str>,
    ) -> Result<(Vec<String>, Vec<Error>), commands::Error> {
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
                let error = Error::new(&entry.to_string_lossy(), None, NO_TEXT);
                found.left.push(error);
                continue;
            };
            let added = if GIT_FILES.contains(&entry) {
                match dir.symlink_metadata(entry) {
                    Ok(file) if file.is_file() => {
                        found.read(entry, |max| source.read_path(entry, max))
                    }
                    _ => {
                        found.left.push(Error::new(entry, None, "is no file"));
                        Ok(())
                    }
                }
            } else if entry.starts_with('.') || entry.eq_ignore_ascii_case(LOGS) {
                Ok(())
            } else {
                found.add(&source, entry, false)
            };
            added.map_err(|error| error.inside(from))?;
        }
        let (mut found, left) = found.finish(from);
        if let Some(name) = name {
            let settings = found
                .iter_mut()
                .find(|(file, _)| file == ProjectSettings::FILE);
            if let Some((file, bytes)) = settings {
                // Parsing can take thousands of times the memory of the text.
                if bytes.len() > MAX_SETTINGS_BYTES {
                    let message = format!(
                        "is larger than {MAX_SETTINGS_BYTES} bytes, so the game can't get a name"
                    );
                    let error = Error::new(file, None, message);
                    return Err(error.with_fix("leave out name").inside(from).into());
                }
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
        Ok((found.into_iter().map(|(path, _)| path).collect(), left))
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

/// A file to write, with the contents that it replaces.
struct NewFile<'a> {
    path: &'a str,
    bytes: &'a [u8],
    old: Option<Vec<u8>>,
}

/// Writes all files with `write`, or none: after a failure, it removes what was not
/// there, and writes the old contents of the replaced files back. Fails with the file
/// and the reason.
fn write_all<'a>(
    project: &Dir,
    files: &[NewFile<'a>],
    write: impl Fn(&Path, &[u8]) -> Result<(), String>,
) -> Result<(), (&'a str, String)> {
    let mut made: Vec<PathBuf> = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let folders = file.path.match_indices('/').try_for_each(|(end, _)| {
            let folder = &file.path[..end];
            if project.symlink_metadata(folder).is_err() {
                made.push(folder.into());
            }
            make_folder(project, folder)
        });
        if file.old.is_none() {
            made.push(file.path.into());
        }
        let written = folders.and_then(|()| write(file.path.as_ref(), file.bytes));
        let Err(mut message) = written else {
            continue;
        };
        // One by one, so that nothing is deleted that someone else put there.
        for place in made.iter().rev() {
            let _ = project
                .remove_file(place)
                .or_else(|_| project.remove_dir(place));
        }
        for before in files[..i].iter().rev() {
            if let Some(old) = &before.old
                && write(before.path.as_ref(), old).is_err()
            {
                message += &format!(", and {} did not get its old contents back", before.path);
            }
        }
        return Err((file.path, message));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_failed_copy_brings_replaced_files_back() {
        let name = format!("isotope-copies-{}", std::process::id());
        let project = std::env::temp_dir().join(name);
        fs::create_dir_all(project.join("menus")).unwrap();
        fs::write(project.join("menus/a.toml"), "old a").unwrap();
        fs::write(project.join("z.toml"), "old z").unwrap();
        let writer = Writer::new(&Folder::open(&project).unwrap()).unwrap();
        let file = |path, old: Option<&str>| NewFile {
            path,
            bytes: b"new",
            old: old.map(|old| old.as_bytes().to_vec()),
        };
        let files = [
            file("menus/a.toml", Some("old a")),
            file("sounds/steps/b.wav", None),
            file("z.toml", Some("old z")),
        ];
        // As if the disk were full at the last file.
        let written = write_all(&writer.dir, &files, |place, bytes| {
            match place == Path::new("z.toml") {
                true => Err("could not be written".into()),
                false => writer.write(place, bytes),
            }
        });
        assert_eq!(written, Err(("z.toml", "could not be written".into())));
        let text = |file: &str| fs::read_to_string(project.join(file)).unwrap();
        assert_eq!(text("menus/a.toml"), "old a");
        assert_eq!(text("z.toml"), "old z");
        assert!(!project.join("sounds").exists());

        write_all(&writer.dir, &files, |place, bytes| {
            writer.write(place, bytes)
        })
        .unwrap();
        assert_eq!(text("menus/a.toml"), "new");
        assert_eq!(text("sounds/steps/b.wav"), "new");
        fs::remove_dir_all(&project).unwrap();
    }
}
