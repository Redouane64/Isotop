// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes files in a way that can be undone, also after the program has ended.
//!
//! Each change keeps the version it replaced in `.isotope/history`, in one of two
//! folders for each file: `undo` and `redo`. The name of a kept version holds its
//! number and the revision of the file that it can replace. If the file has another
//! revision by now, someone else changed it, and undoing would lose their work.
//!
//! A program that is stopped between two files can leave a version of a change
//! that was never made, or already taken back. `Kept::steps` finds them.

mod renaming;

use std::path::Path;

use assets::{Folder, Name, Source};
use cap_std::fs::Dir;
use sha2::{Digest, Sha256};

use crate::commands::field;
use crate::private::{PRIVATE, Writer, make_folder};
use crate::values::{FilePath, GroupPath, MapPath, NewFilePath};
use crate::workspace::new_place;
use crate::{Error, FolderName, NO_MAP, ProjectSettings, SettingsFile, Workspace, in_file, reason};

/// As much as a translation can have, which is more than any other of these files.
const MAX_FILE_BYTES: usize = 512 << 10;
/// Stands for the revision of a file that was deleted.
const DELETED: &str = "deleted";
/// Versions of one file that can be undone, and their bytes together.
const MAX_STEPS: usize = 100;
const MAX_KEPT_BYTES: u64 = 64 << 20;

/// Tells versions of a file apart. Any change gives another one.
pub fn revision(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What can be changed step by step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Map,
    Group,
    /// Any other text, as [`FilePath`] says.
    File,
}

impl FileKind {
    /// What commands and their inputs call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Map => "map",
            Self::Group | Self::File => "file",
        }
    }

    fn check(self, name: &str) -> Result<String, commands::Error> {
        match self {
            Self::Map => field(self.name(), name).map(|name: MapPath| name.to_string()),
            Self::Group => field(self.name(), name).map(|name: GroupPath| name.to_string()),
            Self::File => field(self.name(), name).map(|name: FilePath| name.to_string()),
        }
    }

    pub fn max_bytes(self) -> usize {
        match self {
            Self::Map | Self::Group => map_api::MAX_FILE_BYTES,
            Self::File => MAX_FILE_BYTES,
        }
    }

    /// No command could read or undo a larger one.
    fn check_size(self, text: &[u8]) -> Result<(), String> {
        let max = self.max_bytes();
        match text.len() > max {
            true => Err(format!("would be larger than {max} bytes")),
            false => Ok(()),
        }
    }
}

/// One of the texts that [`Workspace::write_all`] writes.
pub struct NewText<'a> {
    pub name: &'a str,
    /// The version to replace. `None` for a file that is not there yet.
    pub revision: Option<&'a str>,
    pub text: &'a [u8],
}

/// Which way to go through the versions of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Undo,
    Redo,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Self::Undo => "undo",
            Self::Redo => "redo",
        }
    }

    fn back(self) -> Self {
        match self {
            Self::Undo => Self::Redo,
            Self::Redo => Self::Undo,
        }
    }
}

impl Workspace {
    /// Adds a map or another text to a project. Never changes a file that exists.
    pub fn create(
        &self,
        kind: FileKind,
        folder: &str,
        name: &str,
        text: &[u8],
    ) -> Result<(), commands::Error> {
        let name = kind.check(name)?;
        let size = kind.check_size(text);
        size.map_err(|message| Error::new(&name, None, message).inside(folder))?;
        self.create_file(folder, &name, text)
    }

    /// Adds a file to one of the folders of a project. Never changes one that exists.
    pub(crate) fn create_file(
        &self,
        folder: &str,
        name: &str,
        text: &[u8],
    ) -> Result<(), commands::Error> {
        let files = self.find_project(folder)?;
        let failed = |message: String| Error::new(name, None, message).inside(folder);
        let writer = Writer::new(&files).map_err(failed)?;
        make_folder_of(&writer, name).map_err(failed)?;
        let place = new_place(&files, name, name).map_err(|error| error.inside(folder))?;
        writer.write(&place, text).map_err(failed)?;
        Ok(())
    }

    /// The contents of a file that can be changed. Those of a package can't.
    pub fn read(
        &self,
        kind: FileKind,
        folder: &str,
        name: &str,
    ) -> Result<Vec<u8>, commands::Error> {
        let kept = Kept::open(self, kind, folder, name)?;
        Ok(kept.present(kept.read()?)?)
    }

    /// The contents of a text, and the package that it comes from, if it is not the
    /// project's own.
    pub fn read_file(
        &self,
        folder: &str,
        name: &str,
    ) -> Result<(Vec<u8>, Option<FolderName>), commands::Error> {
        let kept = Kept::open(self, FileKind::File, folder, name)?;
        if let Some(own) = kept.read()? {
            return Ok((own, None));
        }
        let project = self.open(folder)?;
        let read = Name::new(&kept.name)
            .and_then(|name| project.files().read(&name, FileKind::File.max_bytes()));
        let text = read.map_err(|error| in_file(&kept.name, error).inside(folder))?;
        Ok((text, project.package_of(&kept.name).cloned()))
    }

    /// Replaces a file if it still has this revision, and keeps the old version.
    pub fn change(
        &self,
        kind: FileKind,
        folder: &str,
        name: &str,
        old_revision: &str,
        text: &[u8],
    ) -> Result<(), commands::Error> {
        self.replace(kind, folder, name, old_revision, Some(text))
    }

    /// Deletes a file if it still has this revision, and keeps the old version.
    pub fn delete(
        &self,
        kind: FileKind,
        folder: &str,
        name: &str,
        old_revision: &str,
    ) -> Result<(), commands::Error> {
        if name == ProjectSettings::FILE {
            let error = Error::new(name, None, "can't be deleted, because it makes the project");
            return Err(error.inside(folder).into());
        }
        self.replace(kind, folder, name, old_revision, None)
    }

    fn replace(
        &self,
        kind: FileKind,
        folder: &str,
        name: &str,
        old_revision: &str,
        new: Option<&[u8]>,
    ) -> Result<(), commands::Error> {
        let kept = Kept::open(self, kind, folder, name)?;
        let fail = |message: String| kept.error(message);
        kind.check_size(new.unwrap_or_default()).map_err(fail)?;
        let writer = Writer::new(&kept.files).map_err(fail)?;
        let old = kept.with_revision(kept.read()?, old_revision)?;
        if new.is_none() {
            kept.refuse_link()?;
        }
        Ok(kept.put(&writer, &old, new).map_err(fail)?)
    }

    /// Adds or replaces several texts of a project. Checks all of them before it writes
    /// the first, and nobody else changes the project meanwhile, so either all are
    /// written or none.
    pub fn write_all(&self, folder: &str, texts: &[NewText]) -> Result<(), commands::Error> {
        let kind = FileKind::File;
        let all = texts
            .iter()
            .map(|new| Kept::open(self, kind, folder, new.name));
        let all: Vec<Kept> = all.collect::<Result<_, _>>()?;
        let Some(first) = all.first() else {
            return Ok(());
        };
        let writer = Writer::new(&first.files).map_err(|message| first.error(message))?;
        let mut old = Vec::new();
        for (i, (kept, new)) in all.iter().zip(texts).enumerate() {
            let fail = |message: String| kept.error(message);
            if all[..i].iter().any(|other| other.name == kept.name) {
                return Err(fail("is there twice".into()).into());
            }
            kind.check_size(new.text).map_err(fail)?;
            let now = kept.read()?;
            old.push(match new.revision {
                None => {
                    make_folder_of(&writer, &kept.name).map_err(fail)?;
                    let place = new_place(&kept.files, &kept.name, &kept.name);
                    place.map_err(|error| error.inside(folder))?;
                    None
                }
                Some(revision) => Some(kept.with_revision(now, revision)?),
            });
        }
        for (i, ((kept, new), before)) in all.iter().zip(texts).zip(&old).enumerate() {
            let written = match before {
                Some(before) => kept.put(&writer, before, Some(new.text)),
                None => writer.write(kept.name.as_ref(), new.text),
            };
            if let Err(message) = written {
                // A version that was kept for a step back stays, as after a program
                // that was stopped here: `Kept::steps` finds it.
                for (kept, before) in all.iter().zip(&old).take(i) {
                    let _ = match before {
                        Some(before) => writer.write(kept.name.as_ref(), before),
                        None => kept.dir.remove_file(&kept.name).map_err(|e| reason(&e)),
                    };
                }
                return Err(kept.error(message).into());
            }
        }
        Ok(())
    }

    /// Deletes a file of a project that is none of its texts, such as a picture. Nothing
    /// is kept of it. Refuses folders and links.
    pub fn delete_other(&self, folder: &str, name: &str) -> Result<(), commands::Error> {
        let name: NewFilePath = field("file", name)?;
        let files = self.find_project(folder)?;
        let fail = |message: String| Error::new(&name, None, message).inside(folder);
        let writer = Writer::new(&files).map_err(fail)?;
        match writer.dir.symlink_metadata(&*name) {
            Ok(found) if found.is_file() => {}
            Ok(_) => return Err(fail("is a link or a folder, and not a file".into()).into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let missing = in_file(&name, assets::Error::Missing);
                return Err(missing.inside(folder).into());
            }
            Err(error) => return Err(fail(reason(&error)).into()),
        }
        let removed = writer.dir.remove_file(&*name);
        Ok(removed.map_err(|error| fail(reason(&error)))?)
    }

    /// Takes the last change of a file back, or makes it again. Returns the
    /// contents that it has now.
    pub fn step(
        &self,
        kind: FileKind,
        folder: &str,
        name: &str,
        step: Step,
    ) -> Result<Vec<u8>, commands::Error> {
        let kept = Kept::open(self, kind, folder, name)?;
        let fail = |message: String| kept.error(message);
        let writer = Writer::new(&kept.files).map_err(fail)?;
        let now = kept.read()?;
        let steps = kept.steps(now.as_deref()).map_err(fail)?;
        let last = steps.of(step).last().cloned();
        let last = match last {
            Some((_, follows, file)) if follows == state(now.as_deref()) => file,
            last => {
                kept.present(now)?;
                let Some(_) = last else {
                    return Err(fail(format!("has nothing to {}", step.name())).into());
                };
                let message = "was changed in another way since, which this would lose";
                let fix = format!("change it with edit-{} instead", kind.name());
                return Err(fail(message.into()).with_fix(fix).into());
            }
        };
        steps.clean(&kept.dir).map_err(fail)?;
        let text = kept.files.read_path(&last, kind.max_bytes());
        let text = text.map_err(|error| in_file(&kept.name, error).inside(folder))?;
        let replaced = kept.replace(&writer, now.as_deref(), Some(&text), step.back());
        replaced.map_err(fail)?;
        kept.dir
            .remove_file(last)
            .map_err(|error| fail(reason(&error)))?;
        Ok(text)
    }

    /// How many changes of a file can be undone, and how many made again.
    pub fn steps(
        &self,
        kind: FileKind,
        folder: &str,
        name: &str,
    ) -> Result<(usize, usize), commands::Error> {
        let kept = Kept::open(self, kind, folder, name)?;
        let steps = kept.steps(kept.read()?.as_deref());
        let steps = steps.map_err(|message| kept.error(message))?;
        Ok((steps.undo.len(), steps.redo.len()))
    }
}

/// Git keeps no empty folders, so the one for this file may be missing.
fn make_folder_of(writer: &Writer, name: &str) -> Result<(), String> {
    match name.split_once('/') {
        Some((folder, _)) => make_folder(&writer.dir, folder),
        None => Ok(()),
    }
}

/// The revision of a file, which may be deleted.
fn state(contents: Option<&[u8]>) -> String {
    contents.map_or_else(|| DELETED.into(), revision)
}

/// The number, the revision that it can replace, and the file, from the project.
type Version = (u32, String, String);

/// The versions to go to from the present one, the oldest first.
struct Steps {
    undo: Vec<Version>,
    redo: Vec<Version>,
    /// From a program that was stopped.
    left_over: Vec<Version>,
}

impl Steps {
    fn of(&self, step: Step) -> &[Version] {
        match step {
            Step::Undo => &self.undo,
            Step::Redo => &self.redo,
        }
    }

    fn clean(self, dir: &Dir) -> Result<(), String> {
        let mut files = self.left_over.iter().map(|(.., file)| file);
        files.try_for_each(|file| dir.remove_file(file).map_err(|error| reason(&error)))
    }
}

/// One file and its kept versions.
struct Kept<'a> {
    workspace: &'a Workspace,
    kind: FileKind,
    files: Folder,
    /// The same folder as `files`.
    dir: Dir,
    /// Of the project, for errors.
    folder: String,
    name: String,
}

impl<'a> Kept<'a> {
    fn open(
        workspace: &'a Workspace,
        kind: FileKind,
        folder: &str,
        name: &str,
    ) -> Result<Self, commands::Error> {
        let name = kind.check(name)?;
        let folder: FolderName = field("folder", folder)?;
        let files = workspace.find_project(&folder)?;
        let dir = files.dir();
        let dir = dir.map_err(|error| Error::new(&folder, None, reason(&error)))?;
        Ok(Self {
            workspace,
            kind,
            files,
            dir,
            folder: folder.to_string(),
            name,
        })
    }

    fn error(&self, message: String) -> Error {
        Error::new(&self.name, None, message).inside(&self.folder)
    }

    /// `None` if the project has no such file of its own.
    fn read(&self) -> Result<Option<Vec<u8>>, Error> {
        let name = Name::new(&self.name);
        let read = name.and_then(|name| self.files.read(&name, self.kind.max_bytes()));
        let text = match read {
            Err(assets::Error::Missing) => return Ok(None),
            read => read.map_err(|error| in_file(&self.name, error).inside(&self.folder))?,
        };
        // One inside of the project could lead to what is not for commands, such as
        // the settings of Git.
        if self.kind != FileKind::Map {
            self.refuse_link()?;
        }
        Ok(Some(text))
    }

    fn refuse_link(&self) -> Result<(), Error> {
        match self.files.find(&self.name).as_deref() == Ok(Path::new(&self.name)) {
            true => Ok(()),
            false => Err(self.error("is a link, and commands only change files".into())),
        }
    }

    /// The contents, if they still have this revision.
    fn with_revision(&self, contents: Option<Vec<u8>>, wanted: &str) -> Result<Vec<u8>, Error> {
        let old = self.present(contents)?;
        if revision(&old) != wanted {
            let error = self.error("has changed since you read it".into());
            return Err(error.with_fix(format!("read it again with read-{}", self.kind.name())));
        }
        Ok(old)
    }

    /// Replaces or deletes the file, which has the contents `old`, and keeps them.
    fn put(&self, writer: &Writer, old: &[u8], new: Option<&[u8]>) -> Result<(), String> {
        let old = Some(old);
        if old == new {
            return Ok(());
        }
        self.steps(old)?.clean(&self.dir)?;
        self.replace(writer, old, new, Step::Undo)?;
        // What was undone belongs to a version that is now gone.
        for (_, _, file) in self.versions(Step::Redo)? {
            let removed = self.dir.remove_file(file);
            removed.map_err(|error| reason(&error))?;
        }
        self.forget_oldest()
    }

    fn present(&self, contents: Option<Vec<u8>>) -> Result<Vec<u8>, Error> {
        contents.ok_or_else(|| {
            let project = self.workspace.open(&self.folder).ok();
            let package = project.and_then(|project| project.package_of(&self.name).cloned());
            let Some(package) = package else {
                let fix = match self.kind {
                    FileKind::Map => NO_MAP,
                    FileKind::Group => "use a group that list-groups names",
                    FileKind::File => {
                        "use a file that list-files names, or make it with write-file"
                    }
                };
                let missing = in_file(&self.name, assets::Error::Missing).with_fix(fix);
                return missing.inside(&self.folder);
            };
            let fix = match self.kind {
                FileKind::Map => {
                    "create-map can make one with the same name and lines, which takes its place"
                }
                FileKind::Group => {
                    "save-group can make one with the same name, which takes its place"
                }
                FileKind::File if self.name.starts_with("scripts/") => {
                    "write-file can put a script with the same type in the project, which takes \
                     its place"
                }
                FileKind::File => {
                    "write-file can make one with the same name and lines, which takes its place"
                }
            };
            self.error(format!("belongs to the package {:?}", &*package))
                .with_fix(fix)
        })
    }

    /// Makes the folders that are missing.
    fn versions_folder(&self, step: Step) -> Result<String, String> {
        let name = self.name.replace('/', "%2F");
        let mut path = String::from(PRIVATE);
        for inner in ["history", &name, step.name()] {
            make_folder(&self.dir, &path)?;
            path = format!("{path}/{inner}");
        }
        make_folder(&self.dir, &path)?;
        Ok(path)
    }

    /// The oldest first.
    fn versions(&self, step: Step) -> Result<Vec<Version>, String> {
        let folder = self.versions_folder(step)?;
        let entries = self.dir.read_dir(&folder).map_err(|e| reason(&e))?;
        let mut versions = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| reason(&error))?;
            // A project from a stranger could have a link here.
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            let name = entry.file_name();
            if let Some(name) = name.to_str()
                && let Some((number, follows)) = name.split_once('-')
                && let Ok(number) = number.parse()
                && is_file
            {
                versions.push((number, follows.into(), format!("{folder}/{name}")));
            }
        }
        versions.sort();
        Ok(versions)
    }

    /// What can be undone and made again if the file has these contents.
    fn steps(&self, now: Option<&[u8]>) -> Result<Steps, String> {
        let now = state(now);
        let [mut undo, mut redo] = [self.versions(Step::Undo)?, self.versions(Step::Redo)?];
        let mut left_over = Vec::new();
        // Whether the file has a version that one of them can replace. Nothing
        // newer than that one ever happened.
        let mut fits = |versions: &mut Vec<Version>| {
            let last = versions.iter().rposition(|(_, follows, _)| *follows == now);
            if let Some(last) = last {
                left_over.extend(versions.split_off(last + 1));
            }
            last.is_some()
        };
        match (fits(&mut undo), fits(&mut redo)) {
            // The other way ends here. If neither fits, someone else changed the file.
            (true, false) => redo.clear(),
            (false, true) => undo.clear(),
            _ => {}
        }
        Ok(Steps {
            undo,
            redo,
            left_over,
        })
    }

    /// Writes or deletes the file, after keeping its old version for a step back from
    /// the new one. There is no step back to a file that was not there.
    fn replace(
        &self,
        writer: &Writer,
        old: Option<&[u8]>,
        new: Option<&[u8]>,
        step: Step,
    ) -> Result<(), String> {
        let last = self.versions(step)?.pop();
        let number = last.map_or(1, |(number, ..)| number.saturating_add(1));
        let version = format!("{number:06}-{}", state(new));
        let version = format!("{}/{version}", self.versions_folder(step)?);
        if let Some(old) = old {
            writer.write(version.as_ref(), old)?;
        }
        let changed = match new {
            Some(new) if old.is_some() => {
                let place = self.files.find(&self.name).map_err(|e| e.to_string());
                place.and_then(|place| writer.write(&place, new))
            }
            Some(new) => make_folder_of(writer, &self.name)
                .and_then(|()| writer.write(self.name.as_ref(), new)),
            None => self.dir.remove_file(&self.name).map_err(|e| reason(&e)),
        };
        changed.inspect_err(|_| {
            let _ = self.dir.remove_file(&version);
        })
    }

    fn forget_oldest(&self) -> Result<(), String> {
        let mut bytes = 0;
        let versions = self.versions(Step::Undo)?;
        for (i, (_, _, file)) in versions.iter().rev().enumerate() {
            bytes += self
                .dir
                .symlink_metadata(file)
                .map_err(|error| reason(&error))?
                .len();
            if i >= MAX_STEPS || bytes > MAX_KEPT_BYTES {
                self.dir.remove_file(file).map_err(|error| reason(&error))?;
            }
        }
        Ok(())
    }
}
