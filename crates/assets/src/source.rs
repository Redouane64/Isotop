// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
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
}

/// When a file was last changed, and its size.
pub type Stamp = (SystemTime, u64);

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
}

/// A folder of loose files, such as a project. It can come from a stranger:
/// nothing outside it is read, not even through a link inside it.
pub struct Folder(PathBuf);

impl Folder {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        // Without links, so that other paths can be compared with it.
        path.canonicalize().map(Self)
    }
}

impl Source for Folder {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, Error> {
        let found = self.0.join(name.as_str()).canonicalize();
        let found = found.map_err(|error| reason(&error))?;
        if !found.starts_with(&self.0) {
            let message = "is a link to somewhere outside its folder";
            return Err(Error::Other(message.into()));
        }
        if !is_spelled_so(&self.0, name).map_err(|error| reason(&error))? {
            return Err(Error::Missing);
        }
        read_file(&found, max)
    }

    fn stamp(&self, name: &Name) -> Option<Stamp> {
        let found = fs::metadata(self.0.join(name.as_str())).ok()?;
        Some((found.modified().ok()?, found.len()))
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

/// The system's own message can hold more than the kind says, such as a path.
fn reason(error: &std::io::Error) -> Error {
    match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => Error::Missing,
        kind => Error::Unreadable(kind.to_string()),
    }
}
