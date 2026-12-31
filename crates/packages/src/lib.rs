// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Packages: one file with the content of a project, to share with others.
//! `docs/packages.md` describes the format.
//!
//! A package can come from a stranger. Opening one checks everything about it
//! but the bytes of its files, and reading a file checks those.

mod build;
mod change;
mod installed;
mod names;

use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs::File;
use std::io::Read;

use assets::{Entry, Name, Source, Stamp, list_names};
use project::{Error, FolderName, Line, ProjectSettings, SettingsFile, Version};
use rawzip::{CompressionMethod, RECOMMENDED_BUFFER_SIZE, ZipArchive, ZipArchiveEntryWayfinder};

pub use build::{Built, build};
pub use change::Change;
pub use installed::{Installed, LOCK, Lock, find, installed, open};
pub use rawzip::{FileReader, ReaderAt};

pub const MAX_FILES: usize = 10_000;
/// The most that the importers read, which is for a model.
pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
/// For the whole package.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;

// Sizes of the parts of a ZIP file, without the names in them.
const FILE_START: u64 = 30;
const FILE_END: u64 = 16;
const LIST_ENTRY: u64 = 46;
const LIST_END: u64 = 22;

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
    zip: ZipArchive<R>,
    /// Sorted by name.
    files: Vec<(Name, ZipArchiveEntryWayfinder)>,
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

impl<R: ReaderAt + AsRef<[u8]>> Package<R> {
    /// The same for a package in memory.
    pub fn from_bytes(bytes: R, script_endings: &[&str]) -> Result<Self, Error> {
        let length = bytes.as_ref().len() as u64;
        Self::check(bytes, length, script_endings)
    }
}

impl<R: ReaderAt> Package<R> {
    fn check(reader: R, length: u64, script_endings: &[&str]) -> Result<Self, Error> {
        if length > MAX_BYTES {
            return Err(too_large());
        }
        let mut buffer = vec![0; RECOMMENDED_BUFFER_SIZE];
        let zip = ZipArchive::with_max_search_space(LIST_END)
            .locate_in_reader(reader, &mut buffer, length)
            .map_err(|_| {
                error_in(PACKAGE, "is not a package, or a part of it is missing")
                    .fix("copy or download it again")
            })?;
        let files = read_list(&zip, length, &mut buffer)?;
        let names: Vec<_> = files.iter().map(|(name, _)| name).collect();
        for name in &names {
            names::check_kind(name, script_endings)?;
        }
        names::check_clashes(&names)?;

        let settings = ProjectSettings::FILE;
        let bytes = Name::new(settings).and_then(|name| read_file(&zip, &files, &name));
        let bytes = bytes.map_err(|error| error_in(settings, error))?;
        let description = describe(&project::parse(&bytes)?, &names)?;
        Ok(Self {
            description,
            zip,
            files,
        })
    }

    /// The names and sizes of its files, sorted by name.
    pub fn files(&self) -> impl Iterator<Item = (&Name, u64)> {
        let files = self.files.iter();
        files.map(|(name, place)| (name, place.uncompressed_size_hint()))
    }
}

impl<R: ReaderAt + Send + Sync> Source for Package<R> {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, assets::Error> {
        if self
            .files()
            .any(|(own, size)| own == name && size > max as u64)
        {
            return Err(format!("is larger than {max} bytes").into());
        }
        read_file(&self.zip, &self.files, name)
    }

    fn stamp(&self, _: &Name) -> Option<Stamp> {
        None
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, assets::Error> {
        list_names(self.files().map(|(name, _)| name.as_str()), folder, max)
    }

    fn real_name(&self, name: &Name) -> Option<String> {
        let lower = name.as_str().to_lowercase();
        let mut names = self.files().map(|(own, _)| own.as_str());
        let real = names.find(|own| own.to_lowercase() == lower)?;
        (real != name.as_str()).then(|| real.into())
    }
}

/// Reads the list of files, and checks that they fill the package without gaps
/// or overlaps. So nothing is hidden in it, and what it holds is never larger
/// than the package itself.
fn read_list<R: ReaderAt>(
    zip: &ZipArchive<R>,
    length: u64,
    buffer: &mut [u8],
) -> Result<Vec<(Name, ZipArchiveEntryWayfinder)>, Error> {
    let damaged = |_| error_in(PACKAGE, "its list of files is damaged").fix(PACK_AGAIN);
    let strange = |file: &str, what| error_in(file, what).fix(PACK_AGAIN);
    let mut files: Vec<(Name, ZipArchiveEntryWayfinder)> = Vec::new();
    let mut entries = zip.entries(buffer);
    let (mut files_end, mut list_length) = (0, LIST_END);
    while let Some(entry) = entries.next_entry().map_err(damaged)? {
        if files.len() == MAX_FILES {
            return Err(too_many());
        }
        let path = entry.file_path();
        let path = std::str::from_utf8(path.as_ref())
            .map_err(|_| strange(PACKAGE, "has a file whose name is not UTF-8"))?;
        let name = names::parse(path)?;
        if let Some((last, _)) = files.last() {
            if *last == name {
                return Err(strange(path, "is there twice"));
            }
            if last.as_str() > name.as_str() {
                return Err(strange(path, "the files are not sorted by name"));
            }
        }
        let size = entry.uncompressed_size_hint();
        if size > MAX_FILE_BYTES as u64 {
            let message = format!("is larger than {MAX_FILE_BYTES} bytes");
            return Err(error_in(path, message));
        }
        if entry.compression_method() != CompressionMethod::STORE
            || entry.compressed_size_hint() != size
            || entry.flags().is_encrypted()
        {
            return Err(strange(path, "is compressed or encrypted"));
        }
        if entry.external_attributes() != 0 {
            return Err(strange(path, "is a link or has permissions"));
        }
        if entry.local_header_offset() != files_end {
            return Err(strange(path, "does not follow the file before it"));
        }
        let name_length = name.as_str().len() as u64;
        files_end += FILE_START + name_length + size + FILE_END;
        list_length += LIST_ENTRY + name_length;
        files.push((name, entry.wayfinder()));
    }
    if zip.directory_offset() != files_end || files_end + list_length != length {
        return Err(strange(PACKAGE, "holds something that is not in its list"));
    }
    Ok(files)
}

fn read_file<R: ReaderAt>(
    zip: &ZipArchive<R>,
    files: &[(Name, ZipArchiveEntryWayfinder)],
    name: &Name,
) -> Result<Vec<u8>, assets::Error> {
    let found = files.binary_search_by(|(own, _)| own.as_str().cmp(name.as_str()));
    let (_, place) = &files[found.map_err(|_| assets::Error::Missing)?];
    let damaged = |_| assets::Error::from("is damaged in the package".to_string());
    let file = zip.get_entry(*place).map_err(damaged)?;
    // Much is there a second time, and some programs only look at that. The sizes
    // come after the content, as `build` writes them.
    let mut buffer = [0; 256];
    let start = file.local_header(&mut buffer).map_err(damaged)?;
    let sizes = (start.compressed_size_hint(), start.uncompressed_size_hint());
    if start.file_path().as_ref() != name.as_str().as_bytes()
        || start.extra_fields().next().is_some()
        || start.compression_method() != CompressionMethod::STORE
        || start.flags().is_encrypted()
        || !start.flags().has_data_descriptor()
        || sizes != (0, 0)
    {
        return Err("is described in two ways in the package".to_string().into());
    }
    let mut bytes = Vec::with_capacity(place.uncompressed_size_hint() as usize);
    file.verifying_reader(file.reader())
        .read_to_end(&mut bytes)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof => {
                damaged(error.into())
            }
            kind => assets::Error::Unreadable(kind.to_string()),
        })?;
    Ok(bytes)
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
        true => Err(too_large()),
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

fn too_many() -> Error {
    error_in(PACKAGE, format!("has more than {MAX_FILES} files"))
}

fn too_large() -> Error {
    error_in(PACKAGE, format!("is larger than {MAX_BYTES} bytes"))
}
