// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::cmp::Reverse;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use project::{Line, ShortName};

use crate::file::{self, MAX_INFO};
use crate::{Error, Info, MAX_BYTES, MAX_FILES, Save};

const ENDING: &str = ".save";
/// Of files that are still being written.
const NEW: &str = ".new";

/// The saved games of one project. It need not exist before the first one.
///
/// Reading, writing and listing can take a while, so a game should do it on another
/// thread.
#[derive(Clone, Debug)]
pub struct Folder {
    path: PathBuf,
    project: Line,
}

/// A file in the folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub name: ShortName,
    /// Or why it can't be loaded.
    pub info: Result<Info, Error>,
}

impl Folder {
    /// Takes the [`project::user_folder`] and the name of the project.
    pub fn for_project(user_folder: &Path, project: &Line) -> Self {
        Self::new(
            project::game_folder(user_folder, project).join("saves"),
            project,
        )
    }

    /// Any other place, such as one that a person names.
    pub fn new(path: PathBuf, project: &Line) -> Self {
        Self {
            path,
            project: project.clone(),
        }
    }

    /// The newest first, and those that can't be loaded last. Only the beginning of
    /// each file is read, so one can still turn out to be damaged. A file whose name
    /// is not a [`ShortName`] is left out. If somebody has put more than [`MAX_FILES`]
    /// there, the oldest are too.
    pub fn list(&self) -> Result<Vec<Listed>, Error> {
        let mut names = self.names()?;
        if names.len() > MAX_FILES {
            let changed = |name: &ShortName| fs::metadata(self.file(name))?.modified();
            names.sort_by_cached_key(|name| Reverse(changed(name).ok()));
            names.truncate(MAX_FILES);
        }
        let mut list: Vec<Listed> = names
            .into_iter()
            .map(|name| Listed {
                info: self.read_info(&name),
                name,
            })
            .collect();
        let saved = |listed: &Listed| listed.info.as_ref().ok().map(|info| info.saved);
        list.sort_by(|a, b| (saved(b), &a.name).cmp(&(saved(a), &b.name)));
        Ok(list)
    }

    /// The one that was saved last, of those in the [`list`](Self::list) that can be
    /// loaded.
    pub fn newest(&self) -> Result<Option<(ShortName, Info)>, Error> {
        let newest = self.list()?.into_iter().next();
        Ok(newest.and_then(|newest| Some((newest.name, newest.info.ok()?))))
    }

    pub fn read(&self, name: &ShortName) -> Result<Save, Error> {
        let (file, length) = self.open(name)?;
        if length > MAX_BYTES as u64 {
            return Err(Error::Damaged("it is too large"));
        }
        file::decode(&read_up_to(file, MAX_BYTES)?, &self.project)
    }

    /// Creates or replaces a saved game. If the program or the computer stops on the way,
    /// the old one is still there. Other programs can do the same at any time.
    pub fn write(&self, name: &ShortName, info: &Info, state: &[u8]) -> Result<(), Error> {
        let bytes = file::encode(&self.project, info, state)?;
        let fail = |error: io::Error| Error::System("saved", error.kind());
        fs::create_dir_all(&self.path).map_err(fail)?;
        let _lock = self.lock();
        let names = self.names()?;
        if names.len() >= MAX_FILES && !names.contains(name) {
            let message = format!("there are {MAX_FILES} saved games already: delete one first");
            return Err(Error::Refused(message));
        }

        // Where locks don't work, two programs can get here at once.
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let (process, count) = (process::id(), COUNT.fetch_add(1, Relaxed));
        let new = format!(".{}-{process}-{count}{NEW}", &**name);
        let new = self.path.join(new);
        let written = write_new(&new, &bytes).and_then(|()| fs::rename(&new, self.file(name)));
        if let Err(error) = written {
            let _ = fs::remove_file(&new);
            return Err(fail(error));
        }
        // On Linux and macOS, only this puts the new name on the disk. Windows can't.
        let _ = File::open(&self.path).and_then(|folder| folder.sync_all());
        Ok(())
    }

    pub fn delete(&self, name: &ShortName) -> Result<(), Error> {
        let _lock = self.lock();
        fs::remove_file(self.file(name)).map_err(|error| reason("deleted", &error))
    }

    fn file(&self, name: &ShortName) -> PathBuf {
        self.path.join(format!("{}{ENDING}", &**name))
    }

    fn names(&self) -> Result<Vec<ShortName>, Error> {
        let fail = |error: io::Error| Error::System("listed", error.kind());
        let entries = match fs::read_dir(&self.path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.map_err(fail)?,
        };
        let mut names = Vec::new();
        for entry in entries {
            let file = entry.map_err(fail)?.file_name();
            let name = file.to_str().and_then(|file| file.strip_suffix(ENDING));
            names.extend(name.and_then(ShortName::new));
        }
        Ok(names)
    }

    /// Waits for other programs, and removes what one left that stopped while it
    /// saved. `None` where the system can't lock.
    fn lock(&self) -> Option<File> {
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(false);
        let lock = options.open(self.path.join(".lock")).ok()?;
        lock.lock().ok()?;
        for entry in fs::read_dir(&self.path).ok()?.flatten() {
            let name = entry.file_name();
            let is_left = |name: &str| name.starts_with('.') && name.ends_with(NEW);
            if name.to_str().is_some_and(is_left) {
                let _ = fs::remove_file(entry.path());
            }
        }
        Some(lock)
    }

    fn read_info(&self, name: &ShortName) -> Result<Info, Error> {
        let (file, length) = self.open(name)?;
        file::decode_info(&read_up_to(file, MAX_INFO)?, length, &self.project)
    }

    /// Also returns its length.
    fn open(&self, name: &ShortName) -> Result<(File, u64), Error> {
        let path = self.file(name);
        let fail = |error: io::Error| reason("read", &error);
        // Opening a pipe or a device could wait forever.
        if !fs::metadata(&path).map_err(fail)?.is_file() {
            return Err(Error::Damaged("it is not a file"));
        }
        let file = File::open(&path).map_err(fail)?;
        let length = file.metadata().map_err(fail)?.len();
        Ok((file, length))
    }
}

fn read_up_to(file: File, max: usize) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let read = file.take(max as u64).read_to_end(&mut bytes);
    read.map_err(|error| reason("read", &error))?;
    Ok(bytes)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    // Otherwise the new name could reach the disk before the contents.
    file.sync_all()
}

/// The system's own message can hold more than the kind says, such as a path.
fn reason(what: &'static str, error: &io::Error) -> Error {
    match error.kind() {
        ErrorKind::NotFound => Error::Missing,
        kind => Error::System(what, kind),
    }
}
