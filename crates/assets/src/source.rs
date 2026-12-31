// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::{Error, Name};

/// Somewhere to find files: a project folder, the program itself, or a package.
///
/// A file can be a source file, or the engine file that was made from it, still
/// with the source file's name.
pub trait Source: Send + Sync {
    /// Fails if the file is larger than `max` bytes.
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, Error>;

    /// Differs after the file has changed. `None` if there is none, or if it
    /// can't change. Called several times a second for each loaded asset.
    fn stamp(&self, name: &Name) -> Option<Stamp>;

    /// What is directly in a folder, in any order. Names that start with a dot
    /// are left out. Fails if there are more than `max` others.
    fn list(&self, _folder: &Name, _max: usize) -> Result<Vec<Entry>, Error> {
        Err(Error::Other("can't be listed".into()))
    }
}

/// Something in a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Without the folder. Some systems allow names here that no [`Name`] can have.
    pub name: String,
    pub kind: EntryKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
    /// Such as a link to a folder, which could go round in circles, or one to
    /// somewhere outside.
    Other,
}

/// When a file was last changed, and its size.
pub type Stamp = (SystemTime, u64);

/// Several sources as one. The first that has a file wins, even if the file is
/// broken there: using the next one would hide the mistake. Folders with the same
/// name become one.
#[derive(Clone)]
pub struct Sources(Arc<[Box<dyn Source>]>);

impl Sources {
    pub fn new(sources: Vec<Box<dyn Source>>) -> Self {
        Self(sources.into())
    }
}

impl Source for Sources {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, Error> {
        let files = self.0.iter().map(|source| source.read(name, max));
        let mut found = files.skip_while(|file| *file == Err(Error::Missing));
        found.next().unwrap_or(Err(Error::Missing))
    }

    fn stamp(&self, name: &Name) -> Option<Stamp> {
        self.0.iter().find_map(|source| source.stamp(name))
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, Error> {
        let mut found: Option<BTreeMap<String, EntryKind>> = None;
        for source in self.0.iter() {
            let entries = match source.list(folder, max) {
                Err(Error::Missing) => continue,
                entries => entries?,
            };
            let found = found.get_or_insert_default();
            for Entry { name, kind } in entries {
                found.entry(name).or_insert(kind);
            }
            if found.len() > max {
                return Err(too_many(max));
            }
        }
        let entries = found.ok_or(Error::Missing)?.into_iter();
        Ok(entries.map(|(name, kind)| Entry { name, kind }).collect())
    }
}

impl fmt::Debug for Sources {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} sources", self.0.len())
    }
}

/// Files built into the program, by name.
pub struct Embedded(pub &'static [(&'static str, &'static [u8])]);

impl Source for Embedded {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, Error> {
        let found = self.0.iter().find(|(own, _)| *own == name.as_str());
        let (_, bytes) = found.ok_or(Error::Missing)?;
        match bytes.len() <= max {
            true => Ok(bytes.to_vec()),
            false => Err(too_large(max)),
        }
    }

    fn stamp(&self, _: &Name) -> Option<Stamp> {
        None
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, Error> {
        list_names(self.0.iter().map(|(name, _)| *name), folder, max)
    }
}

/// What is directly in a folder, for a [`Source`] that knows the names of all its files.
pub fn list_names<'a>(
    names: impl Iterator<Item = &'a str>,
    folder: &Name,
    max: usize,
) -> Result<Vec<Entry>, Error> {
    let inside = |name: &'a str| {
        let name = name.strip_prefix(folder.as_str())?.strip_prefix('/')?;
        Some(match name.split_once('/') {
            Some((folder, _)) => (folder, EntryKind::Folder),
            None => (name, EntryKind::File),
        })
    };
    let entries: BTreeMap<_, _> = names.filter_map(inside).collect();
    if entries.is_empty() {
        return Err(Error::Missing);
    }
    let entries = entries.into_iter().map(|(name, kind)| Entry {
        name: name.into(),
        kind,
    });
    let entries: Vec<_> = entries.filter(|e| !e.name.starts_with('.')).collect();
    match entries.len() <= max {
        true => Ok(entries),
        false => Err(too_many(max)),
    }
}

/// A folder of loose files, such as a project. It can come from a stranger:
/// nothing outside it is read, not even through a link inside it.
pub struct Folder(PathBuf);

impl Folder {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        // Without links, so that other paths can be compared with it.
        path.canonicalize().map(Self)
    }

    /// Where a file or folder is, after following links.
    fn find(&self, name: &Name) -> Result<PathBuf, Error> {
        let found = self.0.join(name.as_str()).canonicalize();
        let found = found.map_err(|error| reason(&error))?;
        if !found.starts_with(&self.0) {
            let message = "is a link to somewhere outside its folder";
            return Err(Error::Other(message.into()));
        }
        match is_spelled_so(&self.0, name).map_err(|error| reason(&error))? {
            true => Ok(found),
            false => Err(Error::Missing),
        }
    }

    fn kind(&self, entry: &fs::DirEntry, name: &str) -> std::io::Result<EntryKind> {
        let kind = entry.file_type()?;
        let is_link_to_file = || {
            let found = Name::new(name).and_then(|name| self.find(&name));
            found.is_ok_and(|found| found.is_file())
        };
        Ok(if kind.is_dir() {
            EntryKind::Folder
        } else if kind.is_file() || kind.is_symlink() && is_link_to_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        })
    }
}

impl Source for Folder {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, Error> {
        read_file(&self.find(name)?, max)
    }

    fn stamp(&self, name: &Name) -> Option<Stamp> {
        let found = fs::metadata(self.0.join(name.as_str())).ok()?;
        Some((found.modified().ok()?, found.len()))
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, Error> {
        let path = self.find(folder)?;
        if !path.is_dir() {
            return Err(Error::Other("is not a folder".into()));
        }
        let fail = |error: std::io::Error| reason(&error);
        let mut entries = Vec::new();
        for entry in fs::read_dir(path).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if entries.len() == max {
                return Err(too_many(max));
            }
            let kind = self.kind(&entry, &format!("{folder}/{name}"));
            let kind = kind.map_err(fail)?;
            entries.push(Entry { name, kind });
        }
        Ok(entries)
    }
}

/// Windows and macOS also find `Brick.PNG` by the name `brick.png`. A game made
/// there would then miss it on Linux, so it is missing everywhere.
fn is_spelled_so(folder: &Path, name: &Name) -> std::io::Result<bool> {
    let mut path = folder.to_path_buf();
    for part in name.as_str().split('/') {
        let mut found = false;
        for entry in fs::read_dir(&path)? {
            found |= entry?.file_name() == part;
        }
        if !found {
            return Ok(false);
        }
        path.push(part);
    }
    Ok(true)
}

pub fn read_file(path: &Path, max: usize) -> Result<Vec<u8>, Error> {
    let found = fs::metadata(path).map_err(|error| reason(&error))?;
    // Opening a pipe or a device could wait forever.
    if !found.is_file() {
        return Err(Error::Other("is not a file".into()));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(max as u64 + 1).read_to_end(&mut bytes))
        .map_err(|error| reason(&error))?;
    match bytes.len() <= max {
        true => Ok(bytes),
        false => Err(too_large(max)),
    }
}

fn too_large(max: usize) -> Error {
    Error::Other(format!("is larger than {max} bytes").into())
}

fn too_many(max: usize) -> Error {
    Error::Other(format!("has more than {max} files").into())
}

/// The system's own message can hold more than the kind says, such as a path.
fn reason(error: &std::io::Error) -> Error {
    match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => Error::Missing,
        kind => Error::Unreadable(kind.to_string()),
    }
}
