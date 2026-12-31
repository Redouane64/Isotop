// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What an exported program holds: a project with its packages, in the same form as a
//! package. `docs/export.md` describes it.

use std::fmt::Write;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use assets::{DERIVED, Folder, Name, Source};
use project::{Error, FolderName, MAX_SETTINGS_BYTES, Project, ProjectSettings, SettingsFile};
use project::{PACKAGES, package_file};
use rawzip::{FileReader, ReaderAt};

use crate::archive::{Archive, Limits, pack};
use crate::installed::{Found, Lock, open_locked, use_together};
use crate::{
    Description, MAX_BYTES, MAX_FILE_BYTES, MAX_FILES, Package, WithFix, describe, error_in,
    in_package, names,
};

const LIMITS: Limits = Limits {
    // Also the light of the maps, and the packages.
    files: 2 * MAX_FILES,
    // Packages are files in it.
    file_bytes: MAX_BYTES,
    // What `programs` can attach.
    bytes: 2 << 30,
};
const LICENSES: [&str; 2] = ["LICENSE.txt", "LICENSE.md"];
/// Files that a package can't have. The icon is another.
const MORE_FILES: [&str; 2] = ["fonts/interface.ttf", "settings.toml"];
/// The folders that a server reads.
const SERVER_FOLDERS: [&str; 6] = [
    "controls",
    "item-scripts",
    "maps",
    // They say which walls hide players.
    "materials",
    "models",
    "scripts",
];

/// Which program gets the content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Game,
    /// Gets less, such as no pictures and sounds, because a server shows and plays nothing.
    Server,
}

impl Purpose {
    fn needs(self, name: &Name) -> bool {
        let name = name.as_str();
        let (folder, _) = name.split_once('/').unwrap_or_default();
        self == Self::Game || name == ProjectSettings::FILE || SERVER_FOLDERS.contains(&folder)
    }
}

/// Packs a project for an exported program. `own` is what [`build`](crate::build) made of
/// it, and `derived` has files from [`assets::derived_file`].
pub fn build_content<R: ReaderAt + Send + Sync>(
    project: &Folder,
    own: &Package<R>,
    script_endings: &[&str],
    purpose: Purpose,
    derived: Vec<(Name, Vec<u8>)>,
) -> Result<Vec<u8>, Error> {
    let read = |files: &dyn Source, name: &Name| {
        let content = files.read(name, MAX_FILE_BYTES);
        content.map_err(|error| error_in(name.as_str(), error))
    };
    let mut files: Vec<(Name, Option<Vec<u8>>)> = Vec::new();
    let own_files = own.files().map(|(name, _)| name);
    let own_files = own_files.filter(|name| purpose.needs(name));
    files.extend(own_files.map(|name| (name.clone(), None)));
    files.extend(derived.into_iter().map(|(name, file)| (name, Some(file))));

    let settings = project::read_settings(own)?;
    let mut more = LICENSES.to_vec();
    if purpose == Purpose::Game {
        more.extend(MORE_FILES);
        more.extend(settings.icon.as_deref());
    }
    for path in more {
        let name = names::parse(path)?;
        match project.read(&name, MAX_FILE_BYTES) {
            Err(assets::Error::Missing) if settings.icon.as_deref() == Some(path) => {
                let message = format!("the icon {path:?} does not exist");
                return Err(error_in(ProjectSettings::FILE, message)
                    .fix("name a PNG file of the project, or remove the setting"));
            }
            Err(assets::Error::Missing) => {}
            Err(error) => return Err(error_in(path, error)),
            Ok(file) => files.push((name, Some(file))),
        }
    }

    let lock = Lock::of(project)?;
    for (name, locked) in &lock.packages {
        let Found {
            names,
            files: inside,
            ..
        } = open_locked(project, name, locked, script_endings)?;
        let names = names.iter().filter(|name| purpose.needs(name));
        let package = pack(names.map(|name| (name, read(&*inside, name))), MAX_BYTES)?;
        files.push((names::parse(&package_file(name))?, Some(package)));
    }

    files.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
    // The icon can also be one of the textures.
    files.dedup_by(|(a, _), (b, _)| a == b);
    let files = files.iter_mut().map(|(name, file)| {
        let file = file.take();
        (&*name, file.map_or_else(|| read(own, name), Ok))
    });
    pack(files, LIMITS.bytes)
}

/// The open content of an exported program.
pub struct Content {
    pub settings: ProjectSettings,
    description: Description,
    files: Vec<(Name, u64)>,
    own: Box<dyn Source>,
    packages: Vec<Found>,
}

impl Content {
    /// Reads `length` bytes from `start` in an open file.
    pub fn open(
        file: File,
        start: u64,
        length: u64,
        script_endings: &[&str],
    ) -> Result<Self, Error> {
        let file = Section {
            reader: Arc::new(FileReader::from(file)),
            start,
            length,
        };
        Self::check(Arc::new(file), length, script_endings)
    }

    /// The same for content in memory.
    pub fn from_bytes(bytes: Arc<[u8]>, script_endings: &[&str]) -> Result<Self, Error> {
        let length = bytes.len() as u64;
        Self::check(Arc::new(bytes), length, script_endings)
    }

    fn check<R: ReaderAt + Send + Sync + 'static>(
        reader: Arc<R>,
        length: u64,
        script_endings: &[&str],
    ) -> Result<Self, Error> {
        let archive = Archive::open(reader.clone(), length, &LIMITS);
        let archive = archive.map_err(|error| in_package(error, "the content of the program"))?;
        let names: Vec<_> = archive.files().map(|(name, _)| name).collect();
        let file = ProjectSettings::FILE;
        let bytes = Name::new(file).and_then(|name| archive.read(&name, MAX_SETTINGS_BYTES));
        let settings: ProjectSettings =
            project::parse(&bytes.map_err(|error| error_in(file, error))?)?;
        let description = describe(&settings, &names)?;
        let is_known = |name: &str| {
            let (folder, _) = name.split_once('/').unwrap_or_default();
            LICENSES.contains(&name)
                || MORE_FILES.contains(&name)
                || settings.icon.as_deref() == Some(name)
                || [DERIVED, PACKAGES].contains(&folder)
        };
        for name in &names {
            if !is_known(name.as_str()) {
                names::check_kind(name, script_endings)?;
            }
        }
        names::check_clashes(&names)?;

        let open = |(name, version): (&FolderName, &project::Version)| {
            let path = package_file(name);
            let place = names::parse(&path).map(|name| archive.place(&name))?;
            let (start, length) = place.map_err(|error| error_in(&path, error))?;
            let bytes = Section {
                reader: reader.clone(),
                start,
                length,
            };
            let package = Package::check(bytes, length, script_endings);
            let package = package.map_err(|error| in_package(error, &path))?;
            match package.description.name == *name && package.description.version == *version {
                true => Ok(Found::new(package)),
                false => Err(error_in(&path, "is another package")),
            }
        };
        let packages = settings.packages.iter().map(open);
        let packages = packages.collect::<Result<_, Error>>()?;
        let files = archive.files().map(|(name, size)| (name.clone(), size));
        Ok(Self {
            files: files.collect(),
            description,
            own: Box::new(archive),
            packages,
            settings,
        })
    }

    /// The names and sizes of its files, sorted by name.
    pub fn files(&self) -> impl Iterator<Item = (&Name, u64)> {
        self.files.iter().map(|(name, size)| (name, *size))
    }

    /// `modules` are the names of those built into the program.
    pub fn project(self, modules: &[&str]) -> Result<Project, Error> {
        let packages = use_together(&*self.own, self.packages)?;
        project::open_from(self.own, packages, modules)
    }

    /// Who made the game and its packages, and what others may do with them. For
    /// whoever plays it, after the licenses of the program.
    pub fn credits(&self) -> String {
        let mut text = String::new();
        let mut add = |about: &Description, rest: &str| {
            let line = "=".repeat(80);
            let (name, version) = (&*about.name, &*about.version);
            let (author, license) = (&*about.author, &*about.license);
            let _ = write!(
                text,
                "\n{line}\n{name} {version}\n{line}\n\nBy {author}\nLicense: {license}\n{rest}"
            );
        };
        let license = LICENSES.iter().filter_map(|name| {
            let file = self.own.read(&Name::new(name).ok()?, MAX_FILE_BYTES).ok()?;
            Some(format!("\n{}\n", String::from_utf8_lossy(&file).trim()))
        });
        add(&self.description, &license.collect::<String>());
        for package in &self.packages {
            add(&package.description, "");
        }
        text
    }

    /// Where this person's files for the game are. `None` if the system does not say
    /// where they belong.
    pub fn player_folder(&self) -> Option<PathBuf> {
        let folder = project::user_folder()?;
        Some(project::game_folder(&folder, &self.settings.name))
    }
}

/// A part of a file, as if it were a file of its own.
struct Section<R> {
    reader: Arc<R>,
    start: u64,
    length: u64,
}

impl<R: ReaderAt> ReaderAt for Section<R> {
    fn read_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
        let left = self.length.saturating_sub(offset);
        let most = buffer
            .len()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        match most {
            0 => Ok(0),
            _ => (self.reader).read_at(&mut buffer[..most], self.start + offset),
        }
    }
}
