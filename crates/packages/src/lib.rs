// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Packages: one file with the content of a project, to share with others.
//! `docs/packages.md` describes the format.
//!
//! A package can come from a stranger. Opening one checks everything about it
//! but the bytes of its files, and reading a file checks those.

mod address;
mod archive;
mod build;
mod change;
mod content;
mod downloads;
mod installed;
mod names;

use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs::File;
use std::io::Read;

use archive::{Archive, Limits};
use assets::{Entry, Name, Source, Stamp};
use project::{
    Error, FolderName, Line, MAX_SETTINGS_BYTES, ProjectSettings, SettingsFile, Version,
};

pub use address::{Address, looks_like_one};
pub use build::{Built, build, build_from, choose};
pub use change::Change;
pub use content::{Content, Download, Purpose, build_content, build_download};
pub use downloads::{Downloads, FinishError, Partial};
pub use installed::{Installed, LOCK, Lock, find, installed, open};
pub use rawzip::{FileReader, ReaderAt};

pub const MAX_FILES: usize = 10_000;
/// The most that the importers read, which is for a model.
pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
/// For the whole package.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;

const LIMITS: Limits = Limits {
    files: MAX_FILES,
    file_bytes: MAX_FILE_BYTES as u64,
    bytes: MAX_BYTES,
};

/// What errors call the package itself.
pub const PACKAGE: &str = "package";
const PACK_AGAIN: &str = "build the package again with Isotope";

/// What a package is, from its `isotope.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    pub name: FolderName,
    pub version: Version,
    pub author: Line,
    pub license: Line,
    /// The oldest version of Isotope that can use it.
    pub engine: Version,
    /// The packages it needs, with their exact versions.
    pub packages: BTreeMap<FolderName, Version>,
    /// The engine modules it needs.
    pub modules: Vec<Line>,
}

/// An open package. `R` holds its bytes, in memory or in a file.
pub struct Package<R> {
    pub description: Description,
    archive: Archive<R>,
}

impl Package<FileReader> {
    /// Reads an open file. `script_endings` are those of the scripting languages that
    /// the program has.
    pub fn open(file: File, script_endings: &[&str]) -> Result<Self, Error> {
        let unreadable = |error: std::io::Error| error_in(PACKAGE, error.kind());
        let length = file.metadata().map_err(unreadable)?.len();
        Self::check(file.into(), length, script_endings)
    }
}

impl<R: ReaderAt + Send + Sync + AsRef<[u8]>> Package<R> {
    /// The same for a package in memory.
    pub fn from_bytes(bytes: R, script_endings: &[&str]) -> Result<Self, Error> {
        let length = bytes.as_ref().len() as u64;
        Self::check(bytes, length, script_endings)
    }
}

impl<R: ReaderAt + Send + Sync> Package<R> {
    fn check(reader: R, length: u64, script_endings: &[&str]) -> Result<Self, Error> {
        let archive = Archive::open(reader, length, &LIMITS)?;
        let names: Vec<_> = archive.files().map(|(name, _)| name).collect();
        for name in &names {
            names::check_kind(name, script_endings)?;
        }
        names::check_clashes(&names)?;

        let settings = ProjectSettings::FILE;
        let bytes = Name::new(settings).and_then(|name| archive.read(&name, MAX_SETTINGS_BYTES));
        let bytes = bytes.map_err(|error| error_in(settings, error))?;
        let description = describe(&project::parse(&bytes)?, &names)?;
        Ok(Self {
            description,
            archive,
        })
    }
}

impl<R: ReaderAt> Package<R> {
    /// The names and sizes of its files, sorted by name.
    pub fn files(&self) -> impl Iterator<Item = (&Name, u64)> {
        self.archive.files()
    }
}

impl<R: ReaderAt + Send + Sync> Source for Package<R> {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, assets::Error> {
        self.archive.read(name, max)
    }

    fn stamp(&self, _: &Name) -> Option<Stamp> {
        None
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, assets::Error> {
        self.archive.list(folder, max)
    }

    fn real_name(&self, name: &Name) -> Option<String> {
        self.archive.real_name(name)
    }
}

fn describe(settings: &ProjectSettings, names: &[&Name]) -> Result<Description, Error> {
    let error = |message: String| error_in(ProjectSettings::FILE, message);
    let name = FolderName::new(&settings.name).ok_or_else(|| {
        let expected = FolderName::EXPECTED;
        error("the name can't be that of a package".into()).fix(format!("write {expected}"))
    })?;
    let engine = settings.engine.clone().ok_or_else(|| {
        let this = env!("CARGO_PKG_VERSION");
        error("does not say which version of Isotope the package needs".into())
            .fix(format!("add engine = \"{this}\""))
    })?;
    let map: &str = settings.start_map.get_ref();
    if !names.iter().any(|name| name.as_str() == map) {
        return Err(error(format!("the start map {map:?} does not exist"))
            .fix("name a map that is in the maps folder"));
    }
    let modules = settings
        .modules
        .iter()
        .map(|module| module.get_ref().clone());
    Ok(Description {
        name,
        version: settings.version.clone(),
        author: settings.author.clone(),
        license: settings.license.clone(),
        engine,
        packages: settings.packages.clone(),
        modules: modules.collect(),
    })
}

impl Description {
    /// Why this version of Isotope can't use it, if that is so.
    pub fn too_new(&self) -> Option<Error> {
        let numbers = |version: &str| -> Vec<u32> {
            let parts = version.split('.');
            parts.filter_map(|part| part.parse().ok()).collect()
        };
        let (needed, this): (&Version, _) = (&self.engine, env!("CARGO_PKG_VERSION"));
        (numbers(needed) > numbers(this)).then(|| {
            let message = format!("needs Isotope {}, and this is {this}", &**needed);
            error_in(ProjectSettings::FILE, message).fix("use a newer version of Isotope")
        })
    }
}

/// Lets an error name the file from the folder around `place`, which is a package.
pub fn in_package(error: Error, place: &str) -> Error {
    match error.file == PACKAGE {
        true => Error {
            file: place.into(),
            ..error
        },
        false => error.inside(place),
    }
}

/// Reads a whole package that is not opened yet.
pub fn read(file: File) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let read = file.take(MAX_BYTES + 1).read_to_end(&mut bytes);
    read.map_err(|error| error_in(PACKAGE, error.kind()))?;
    match bytes.len() as u64 > MAX_BYTES {
        true => Err(too_large(MAX_BYTES)),
        false => Ok(bytes),
    }
}

/// `file` can come from a stranger, and be of any length.
fn error_in(file: &str, message: impl Display) -> Error {
    let file: String = file.chars().take(200).collect();
    Error {
        file: file.escape_debug().to_string(),
        line: None,
        message: message.to_string(),
        fix: None,
    }
}

trait WithFix {
    fn fix(self, fix: impl Into<String>) -> Self;
}

impl WithFix for Error {
    fn fix(self, fix: impl Into<String>) -> Self {
        Self {
            fix: Some(fix.into()),
            ..self
        }
    }
}

fn too_many(max: usize) -> Error {
    error_in(PACKAGE, format!("has more than {max} files"))
}

fn too_large(max: u64) -> Error {
    error_in(PACKAGE, format!("is larger than {max} bytes"))
}
