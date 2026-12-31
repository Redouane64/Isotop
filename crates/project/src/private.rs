// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The folder for what belongs to one copy of a project and not into Git.
//!
//! The program or the computer can stop at any moment. So each file is written
//! under another name first, and only then gets its own.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::settings::MAX_BYTES;
use crate::{Error, Project, SettingsFile, Workspace, parse, read_inside, reason};

pub const PRIVATE: &str = ".isotope";

/// The window of the editor and an agent can change maps from two threads.
static CHANGING: Mutex<()> = Mutex::new(());

/// Only one at a time can write to a project. Waits for the others, also for
/// those in other programs.
pub struct Writer {
    folder: PathBuf,
    /// The system unlocks it when the program ends, however that happens.
    _lock: File,
    _alone: MutexGuard<'static, ()>,
}

impl Writer {
    pub fn new(project: &Project) -> Result<Self, String> {
        let alone = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = make_folder(&project.folder, PRIVATE)?;
        let path = folder.join("lock");
        // A project from a stranger could have a link here.
        if fs::symlink_metadata(&path).is_ok_and(|found| !found.is_file()) {
            return Err(format!("needs {PRIVATE}/lock, but that is not a file"));
        }
        let mut options = File::options();
        let lock = options.write(true).create(true).truncate(false).open(path);
        let lock = lock.map_err(|error| reason(&error))?;
        // Some network folders can't, and there it works as long as only one
        // program changes the project.
        let _ = lock.lock();
        let writer = Self {
            folder,
            _lock: lock,
            _alone: alone,
        };
        let ignore = writer.folder.join(".gitignore");
        if fs::symlink_metadata(&ignore).is_err() {
            writer.write(&ignore, b"*\n")?;
        }
        Ok(writer)
    }

    /// Creates or replaces a file. Whatever happens, it then has either its old
    /// contents or all of the new ones.
    pub fn write(&self, place: &Path, bytes: &[u8]) -> Result<(), String> {
        let new = self.folder.join("new");
        // Left over from a program that was stopped.
        let _ = fs::remove_file(&new);
        let written = File::create_new(&new).and_then(|mut file| {
            file.write_all(bytes)?;
            // Otherwise the new name could reach the disk before the contents.
            file.sync_all()?;
            drop(file);
            fs::rename(&new, place)
        });
        written.map_err(|error| {
            let _ = fs::remove_file(&new);
            format!("could not be written ({})", reason(&error))
        })
    }
}

/// What the window of the editor remembers of a project.
impl Workspace {
    /// `None` if there is nothing that can be used.
    pub(crate) fn kept<S: SettingsFile>(&self, folder: &str) -> Option<S> {
        let project = self.open(folder).ok()?;
        let file = format!("{PRIVATE}/{}", S::FILE);
        parse(&read_inside(&project.folder, &file, MAX_BYTES).ok()?).ok()
    }

    pub(crate) fn keep<S: SettingsFile>(
        &self,
        folder: &str,
        text: &str,
    ) -> Result<(), commands::Error> {
        let project = self.open(folder)?;
        let written = Writer::new(&project).and_then(|writer| {
            let place = project.folder.join(PRIVATE).join(S::FILE);
            writer.write(&place, text.as_bytes())
        });
        written.map_err(|message| Error::new(S::FILE, None, message).inside(folder))?;
        Ok(())
    }
}

/// A folder directly inside another, made if it is missing. Refuses links, which
/// could lead out of the project.
pub fn make_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let path = parent.join(name);
    match fs::create_dir(&path) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => {
            return Err(format!("needs the folder {name}: {}", reason(&error)));
        }
        _ => {}
    }
    match fs::symlink_metadata(&path) {
        Ok(found) if found.is_dir() => Ok(path),
        _ => Err(format!("needs a folder {name}, but that is something else")),
    }
}
