// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes maps in a way that can be undone, also after the program has ended.
//!
//! Each change keeps the version it replaced in `.isotope/history`, in one of two
//! folders for each map: `undo` and `redo`. The name of a kept file holds its
//! number and the revision of the map that it can replace. If the map has another
//! revision by now, someone else changed it, and undoing would lose their work.
//!
//! A program that is stopped between two files can leave a version of a change
//! that was never made, or already taken back. `Kept::steps` finds them.

use std::fs;
use std::path::PathBuf;

use sha2::{Digest, Sha256};

use crate::commands::field;
use crate::private::{PRIVATE, Writer, make_folder};
use crate::values::MapPath;
use crate::{Error, FolderName, Problem, Project, Workspace, find_file, read, reason, resolve};

const MAX_MAPS: usize = 1000;
/// Folders inside `maps`, counting itself.
const MAX_DEPTH: usize = 8;
/// Versions of one map that can be undone, and their bytes together.
const MAX_STEPS: usize = 100;
const MAX_KEPT_BYTES: u64 = 64 << 20;

/// Tells versions of a file apart. Any change gives another one.
pub fn revision(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Which way to go through the versions of a map.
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

impl Project {
    /// The names of its maps, sorted. Names that start with a dot, or that no map
    /// can have, are left out.
    pub fn map_names(&self) -> Result<Vec<String>, Error> {
        let mut names = Vec::new();
        let mut folders = vec![("maps".to_string(), 1)];
        while let Some((folder, depth)) = folders.pop() {
            let fail = |message| Error::new(&folder, None, message);
            let path = match resolve(&self.folder, &folder) {
                Ok(path) => path,
                Err(Problem::Missing) => continue,
                Err(Problem::Other(message)) => return Err(fail(message)),
            };
            let entries = fs::read_dir(path).map_err(|error| fail(reason(&error)))?;
            for entry in entries {
                let entry = entry.map_err(|error| fail(reason(&error)))?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let kind = entry.file_type().map_err(|error| fail(reason(&error)))?;
                let path = format!("{folder}/{name}");
                if name.starts_with('.') || MapPath::new(&path).is_none() {
                    continue;
                }
                // Links to folders could go round in circles.
                if kind.is_dir() {
                    if depth < MAX_DEPTH {
                        folders.push((path, depth + 1));
                    }
                } else if find_file(&self.folder, &path).is_ok() {
                    names.push(path);
                }
                if names.len() + folders.len() > MAX_MAPS {
                    return Err(fail(format!("has more than {MAX_MAPS} files")));
                }
            }
        }
        names.sort();
        Ok(names)
    }
}

impl Workspace {
    /// Adds a map to a project. Never changes a file that exists.
    pub fn create_map(&self, folder: &str, map: &str, text: &[u8]) -> Result<(), commands::Error> {
        let name: MapPath = field("map", map)?;
        let project = self.open(folder)?;
        let failed = |message: String| Error::new(&name, None, message).inside(folder);
        // Git keeps no empty folders.
        make_folder(&project.folder, "maps").map_err(failed)?;
        let writer = Writer::new(&project).map_err(failed)?;
        let place = self.new_place("map", &format!("{folder}/{}", &*name))?;
        writer.write(&place, text).map_err(failed)?;
        Ok(())
    }

    /// Replaces a map if it still has this revision, and keeps the old version.
    pub fn change_map(
        &self,
        folder: &str,
        map: &str,
        old_revision: &str,
        text: &[u8],
    ) -> Result<(), commands::Error> {
        let kept = Kept::open(self, folder, map)?;
        let fail = |message: String| kept.error(message).inside(folder);
        let writer = Writer::new(&kept.project).map_err(fail)?;
        let old = kept.read()?;
        if revision(&old) != old_revision {
            let error = fail("has changed since you read it".into());
            return Err(error.with_fix("read it again with read-map").into());
        }
        if old == text {
            return Ok(());
        }
        kept.steps(&old).and_then(Steps::clean).map_err(fail)?;
        let replaced = kept.replace(&writer, &old, text, Step::Undo);
        replaced.map_err(fail)?;
        // What was undone belongs to a version that is now gone.
        for (_, _, file) in kept.versions(Step::Redo).map_err(fail)? {
            fs::remove_file(file).map_err(|error| fail(reason(&error)))?;
        }
        kept.forget_oldest().map_err(fail)?;
        Ok(())
    }

    /// Takes the last change of a map back, or makes it again. Returns the
    /// contents that it has now.
    pub fn step_map(
        &self,
        folder: &str,
        map: &str,
        step: Step,
    ) -> Result<Vec<u8>, commands::Error> {
        let kept = Kept::open(self, folder, map)?;
        let fail = |message: String| kept.error(message).inside(folder);
        let writer = Writer::new(&kept.project).map_err(fail)?;
        let now = kept.read()?;
        let steps = kept.steps(&now).map_err(fail)?;
        let Some((_, follows, file)) = steps.of(step).last().cloned() else {
            return Err(fail(format!("has nothing to {}", step.name())).into());
        };
        if revision(&now) != follows {
            let message = "was changed in another way since, which this would lose";
            let fix = "change it with edit-map instead";
            return Err(fail(message.into()).with_fix(fix).into());
        }
        steps.clean().map_err(fail)?;
        let text = read(&file, &kept.map, map_api::MAX_FILE_BYTES)
            .map_err(|error| error.inside(folder))?;
        let replaced = kept.replace(&writer, &now, &text, step.back());
        replaced.map_err(fail)?;
        fs::remove_file(file).map_err(|error| fail(reason(&error)))?;
        Ok(text)
    }

    /// How many changes of a map can be undone, and how many made again.
    pub fn map_steps(&self, folder: &str, map: &str) -> Result<(usize, usize), commands::Error> {
        let kept = Kept::open(self, folder, map)?;
        let steps = kept.steps(&kept.read()?);
        let steps = steps.map_err(|message| kept.error(message).inside(folder))?;
        Ok((steps.undo.len(), steps.redo.len()))
    }
}

/// The number, the revision that it can replace, and the file.
type Version = (u32, String, PathBuf);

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

    fn clean(self) -> Result<(), String> {
        let mut files = self.left_over.iter().map(|(.., file)| file);
        files.try_for_each(|file| fs::remove_file(file).map_err(|error| reason(&error)))
    }
}

/// One map and its kept versions.
struct Kept {
    project: Project,
    /// Of the project, for errors.
    folder: String,
    map: MapPath,
}

impl Kept {
    fn open(workspace: &Workspace, folder: &str, map: &str) -> Result<Self, commands::Error> {
        let map: MapPath = field("map", map)?;
        let folder: FolderName = field("folder", folder)?;
        Ok(Self {
            project: workspace.open(&folder)?,
            folder: folder.to_string(),
            map,
        })
    }

    fn error(&self, message: String) -> Error {
        Error::new(&self.map, None, message)
    }

    fn read(&self) -> Result<Vec<u8>, Error> {
        let read = self.project.read_map(&self.map);
        read.map_err(|error| error.inside(&self.folder))
    }

    /// Makes the folders that are missing.
    fn versions_folder(&self, step: Step) -> Result<PathBuf, String> {
        let private = make_folder(&self.project.folder, PRIVATE)?;
        let history = make_folder(&private, "history")?;
        let map = make_folder(&history, &self.map.replace('/', "%2F"))?;
        make_folder(&map, step.name())
    }

    /// The oldest first.
    fn versions(&self, step: Step) -> Result<Vec<Version>, String> {
        let entries = fs::read_dir(self.versions_folder(step)?).map_err(|e| reason(&e))?;
        let mut versions = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| reason(&error))?;
            // A project from a stranger could have a link here.
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            let name = entry.file_name();
            let parts = name.to_str().and_then(|name| name.split_once('-'));
            if let Some((number, follows)) = parts
                && let Ok(number) = number.parse()
                && is_file
            {
                versions.push((number, follows.into(), entry.path()));
            }
        }
        versions.sort();
        Ok(versions)
    }

    /// What can be undone and made again if the map has these contents.
    fn steps(&self, now: &[u8]) -> Result<Steps, String> {
        let now = revision(now);
        let [mut undo, mut redo] = [self.versions(Step::Undo)?, self.versions(Step::Redo)?];
        let mut left_over = Vec::new();
        // Whether the map has a version that one of them can replace. Nothing
        // newer than that one ever happened.
        let mut fits = |versions: &mut Vec<Version>| {
            let last = versions.iter().rposition(|(_, follows, _)| *follows == now);
            if let Some(last) = last {
                left_over.extend(versions.split_off(last + 1));
            }
            last.is_some()
        };
        match (fits(&mut undo), fits(&mut redo)) {
            // The other way ends here. If neither fits, someone else changed the map.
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

    /// Writes the map, after keeping its old version for a step back from the new
    /// one.
    fn replace(&self, writer: &Writer, old: &[u8], new: &[u8], step: Step) -> Result<(), String> {
        let last = self.versions(step)?.pop();
        let number = last.map_or(1, |(number, ..)| number.saturating_add(1));
        let name = format!("{number:06}-{}", revision(new));
        let version = self.versions_folder(step)?.join(name);
        let place = find_file(&self.project.folder, &self.map)?;
        writer.write(&version, old)?;
        writer.write(&place, new).inspect_err(|_| {
            let _ = fs::remove_file(&version);
        })
    }

    fn forget_oldest(&self) -> Result<(), String> {
        let mut bytes = 0;
        let versions = self.versions(Step::Undo)?;
        for (i, (_, _, file)) in versions.iter().rev().enumerate() {
            bytes += fs::metadata(file).map_err(|error| reason(&error))?.len();
            if i >= MAX_STEPS || bytes > MAX_KEPT_BYTES {
                fs::remove_file(file).map_err(|error| reason(&error))?;
            }
        }
        Ok(())
    }
}
