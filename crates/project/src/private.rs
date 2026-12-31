// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The folder for what belongs to one copy of a project and not into Git.
//!
//! The program or the computer can stop at any moment. So each file is written
//! under another name first, and only then gets its own.

use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use assets::Folder;
use cap_std::fs::{Dir, OpenOptions};

use crate::settings::MAX_BYTES;
use crate::{Error, SettingsFile, Workspace, parse, reason};

pub const PRIVATE: &str = ".isotope";

/// The window of the editor and an agent can change maps from two threads.
static CHANGING: Mutex<()> = Mutex::new(());

/// Only one at a time can write to a project. Waits for the others, also for
/// those in other programs.
pub struct Writer {
    /// The project. No path leads out of it, also if another program swaps
    /// something in it for a link.
    pub dir: Dir,
    /// The system unlocks it when the program ends, however that happens.
    _lock: File,
    _alone: MutexGuard<'static, ()>,
}

impl Writer {
    pub fn new(project: &Folder) -> Result<Self, String> {
        let alone = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = project.dir().map_err(|error| reason(&error))?;
        make_folder(&dir, PRIVATE)?;
        let path = format!("{PRIVATE}/lock");
        // A project from a stranger could have a link here.
        if dir
            .symlink_metadata(&path)
            .is_ok_and(|found| !found.is_file())
        {
            return Err(format!("needs {path}, but that is not a file"));
        }
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(false);
        let lock = dir.open_with(path, options);
        let lock = lock.map_err(|error| reason(&error))?.into_std();
        // Some network folders can't, and there it works as long as only one
        // program changes the project.
        let _ = lock.lock();
        let writer = Self {
            dir,
            _lock: lock,
            _alone: alone,
        };
        let ignore = format!("{PRIVATE}/.gitignore");
        if writer.dir.symlink_metadata(&ignore).is_err() {
            writer.write(ignore.as_ref(), b"*\n")?;
        }
        Ok(writer)
    }

    /// Creates or replaces a file. Whatever happens, it then has either its old
    /// contents or all of the new ones. `place` starts at the project.
    pub fn write(&self, place: &Path, bytes: &[u8]) -> Result<(), String> {
        let new = format!("{PRIVATE}/new");
        // Left over from a program that was stopped.
        let _ = self.dir.remove_file(&new);
        let mut options = OpenOptions::new();
        let options = options.write(true).create_new(true);
        let written = self.dir.open_with(&new, options).and_then(|mut file| {
            file.write_all(bytes)?;
            // Otherwise the new name could reach the disk before the contents.
            file.sync_all()?;
            drop(file);
            self.dir.rename(&new, &self.dir, place)
        });
        written.map_err(|error| {
            let _ = self.dir.remove_file(&new);
            format!("could not be written ({})", reason(&error))
        })
    }
}

/// What the window of the editor remembers of a project.
impl Workspace {
    /// `None` if there is nothing that can be used.
    pub(crate) fn kept<S: SettingsFile>(&self, folder: &str) -> Option<S> {
        let (_, files) = self.open_files(folder).ok()?;
        let file = format!("{PRIVATE}/{}", S::FILE);
        parse(&files.read_path(&file, MAX_BYTES).ok()?).ok()
    }

    /// Makes a folder for files that belong to this copy of the project, if it is missing.
    pub fn private_folder(&self, folder: &str, name: &str) -> Result<PathBuf, commands::Error> {
        let (_, project) = self.open_files(folder)?;
        let path = format!("{PRIVATE}/{name}");
        let made = Writer::new(&project).and_then(|writer| make_folder(&writer.dir, &path));
        made.map_err(|message| Error::new(&path, None, message).inside(folder))?;
        Ok(self.folder.join(folder).join(path))
    }

    pub(crate) fn keep<S: SettingsFile>(
        &self,
        folder: &str,
        text: &str,
    ) -> Result<(), commands::Error> {
        let (_, project) = self.open_files(folder)?;
        let written = Writer::new(&project).and_then(|writer| {
            let place = format!("{PRIVATE}/{}", S::FILE);
            writer.write(place.as_ref(), text.as_bytes())
        });
        written.map_err(|message| Error::new(S::FILE, None, message).inside(folder))?;
        Ok(())
    }
}

/// Makes a folder if it is missing. The one around it exists. Refuses links, which
/// could lead out of the project.
pub fn make_folder(project: &Dir, path: &str) -> Result<(), String> {
    match project.create_dir(path) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => {
            return Err(format!("needs the folder {path}: {}", reason(&error)));
        }
        _ => {}
    }
    match project.symlink_metadata(path) {
        Ok(found) if found.is_dir() => Ok(()),
        _ => Err(format!("needs a folder {path}, but that is something else")),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    /// Swaps things while the project is being written, as another program could.
    #[test]
    fn what_becomes_a_link_is_not_written_through() {
        let name = format!("isotope-written-{}", std::process::id());
        let temp = std::env::temp_dir().join(name);
        let (project, outside) = (temp.join("game"), temp.join("outside"));
        fs::create_dir_all(project.join("maps")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("a.map"), "theirs").unwrap();
        let writer = Writer::new(&Folder::open(&project).unwrap()).unwrap();
        let place = Path::new("maps/a.map");
        writer.write(place, b"1").unwrap();
        assert_eq!(fs::read(project.join(place)).unwrap(), b"1");

        fs::remove_dir_all(project.join("maps")).unwrap();
        symlink(&outside, project.join("maps")).unwrap();
        writer.write(place, b"2").unwrap_err();
        fs::remove_dir_all(project.join(PRIVATE)).unwrap();
        symlink(&outside, project.join(PRIVATE)).unwrap();
        writer.write(Path::new("b.map"), b"3").unwrap_err();
        assert_eq!(fs::read(outside.join("a.map")).unwrap(), b"theirs");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        fs::remove_dir_all(&temp).unwrap();
    }
}
