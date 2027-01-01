// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What an exported program holds, and what players download from a server: a project
//! with its packages, in the same form as a package. `docs/export.md` describes it.

use std::fmt::Write;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use assets::{DERIVED, Folder, Name, Source};
use project::{
    Error, FolderName, FontFile, MAX_FONTS, MAX_SETTINGS_BYTES, Project, ProjectSettings,
    SettingsFile,
};
use project::{PACKAGES, package_file};
use rawzip::{FileReader, ReaderAt};
use sha2::{Digest, Sha256};

use crate::archive::{Archive, Limits, pack};
use crate::installed::{Found, Lock, MAX_PACKAGES, check_needs, find, open_locked, use_together};
use crate::{
    Description, MAX_BYTES, MAX_FILE_BYTES, MAX_FILES, PACKAGE, Package, WithFix, build, describe,
    error_in, in_package, names, too_large,
};

const LIMITS: Limits = Limits {
    // Also the light of the maps, and the packages.
    files: 2 * MAX_FILES,
    // Packages are files in it.
    file_bytes: MAX_BYTES,
    // What `programs` can attach.
    bytes: 2 << 30,
};
/// For what comes from a stranger.
const DOWNLOAD_LIMITS: Limits = Limits {
    // Also the packages, a license in both forms, the settings below, the icon and the fonts.
    files: MAX_FILES + MAX_PACKAGES + 4 + MAX_FONTS,
    file_bytes: MAX_BYTES,
    bytes: MAX_BYTES,
};
/// What errors call a download itself.
const DOWNLOAD: &str = "the download";
const LICENSES: [&str; 2] = ["LICENSE.txt", "LICENSE.md"];
/// A file that a package can't have. The fonts and the icon are others.
const GAME_SETTINGS: &str = "settings.toml";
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
/// The folders that only a server and the editor read. Scripts can hold secrets.
const HIDDEN_FOLDERS: [&str; 2] = ["groups", "scripts"];

/// Which program gets the content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Game,
    /// Gets less, such as no pictures and sounds, because a server shows and plays nothing.
    Server,
    /// Gets what a game does, but for what only the server may know.
    Player,
}

impl Purpose {
    fn needs(self, name: &Name) -> bool {
        let name = name.as_str();
        let (folder, _) = name.split_once('/').unwrap_or_default();
        match self {
            Self::Game => true,
            Self::Server => name == ProjectSettings::FILE || SERVER_FOLDERS.contains(&folder),
            Self::Player => !HIDDEN_FOLDERS.contains(&folder),
        }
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
    pack_content(project, own, script_endings, purpose, derived, LIMITS.bytes)
}

fn pack_content<R: ReaderAt + Send + Sync>(
    project: &Folder,
    own: &Package<R>,
    script_endings: &[&str],
    purpose: Purpose,
    derived: Vec<(Name, Vec<u8>)>,
    max: u64,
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
    let fonts;
    let mut more = LICENSES.to_vec();
    if purpose != Purpose::Server {
        more.push(GAME_SETTINGS);
        more.extend(settings.icon.as_deref());
        fonts = FontFile::all(|folder, max| project.list(folder, max))?;
        more.extend(fonts.iter().map(|font| font.file.as_str()));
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
    pack(files, max)
}

/// What players download from a server.
#[derive(Debug)]
pub struct Download {
    /// The same for the same project, on every system.
    pub bytes: Vec<u8>,
    pub sha256: [u8; 32],
    pub description: Description,
}

/// Builds the project in `folder` with its packages for the players of a server, who
/// open it with [`Content::open_download`]. It lacks what only the server may know.
pub fn build_download(folder: &Path, script_endings: &[&str]) -> Result<Download, Error> {
    build_download_within(folder, script_endings, MAX_BYTES)
}

fn build_download_within(
    folder: &Path,
    script_endings: &[&str],
    max: u64,
) -> Result<Download, Error> {
    let own = Package::from_bytes(build(folder, script_endings)?.bytes, script_endings)?;
    let project = Folder::open(folder).map_err(|error| error_in("project", error.kind()))?;
    // Players refuse packages that don't fit together.
    find(&project, &project::read_settings(&own)?, script_endings)?;
    if let Some(error) = own.description.too_new() {
        return Err(error);
    }
    let purpose = Purpose::Player;
    let bytes = pack_content(&project, &own, script_endings, purpose, Vec::new(), max);
    let bytes = bytes.and_then(|bytes| match bytes.len() as u64 > max {
        true => Err(too_large(max)),
        false => Ok(bytes),
    });
    let bytes = bytes.map_err(|error| match error.file == PACKAGE {
        true => in_package(error, DOWNLOAD)
            .fix("make pictures, sounds and models smaller, or remove some"),
        false => error,
    })?;
    Ok(Download {
        sha256: Sha256::digest(&bytes).into(),
        bytes,
        description: own.description,
    })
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

    /// Opens a whole file that a server sent. It gets all the checks of a package,
    /// because the server can be a stranger's.
    pub fn open_download(file: File, script_endings: &[&str]) -> Result<Self, Error> {
        let length = file.metadata();
        let length = length.map_err(|error| error_in(DOWNLOAD, error.kind()))?;
        let file = Arc::new(FileReader::from(file));
        Self::check_download(file, length.len(), script_endings)
    }

    fn check_download<R: ReaderAt + Send + Sync + 'static>(
        reader: Arc<R>,
        length: u64,
        script_endings: &[&str],
    ) -> Result<Self, Error> {
        let archive = Archive::open(reader.clone(), length, &DOWNLOAD_LIMITS);
        let archive = archive.map_err(|error| in_package(error, DOWNLOAD))?;
        let content = Self::check_archive(reader, archive, script_endings, |settings, about| {
            if settings.packages.len() > MAX_PACKAGES {
                let message = format!("a project can use {MAX_PACKAGES} packages");
                return Err(error_in(ProjectSettings::FILE, message));
            }
            about.too_new().map_or(Ok(()), Err)
        })?;

        let packages = &content.settings.packages;
        for (name, size) in content.files() {
            let path = name.as_str();
            match path.split_once('/').unwrap_or_default().0 {
                // The importers trust it. The icon could be in it too.
                DERIVED => return Err(error_in(path, "can't be in a download")),
                PACKAGES if !packages.keys().any(|name| package_file(name) == path) => {
                    let message = format!("{} does not name this package", ProjectSettings::FILE);
                    return Err(error_in(path, message));
                }
                PACKAGES => {}
                _ if size > MAX_FILE_BYTES as u64 => {
                    let message = format!("is larger than {MAX_FILE_BYTES} bytes");
                    return Err(error_in(path, message));
                }
                _ => {}
            }
        }
        for Found { description, .. } in &content.packages {
            if let Some(error) = description.too_new() {
                return Err(error.inside(&package_file(&description.name)));
            }
            check_needs(description, |name| packages.get(name))?;
        }
        Ok(content)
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
        Self::check_archive(reader, archive, script_endings, |_, _| Ok(()))
    }

    /// `check` looks at the settings before any package is opened.
    fn check_archive<R: ReaderAt + Send + Sync + 'static>(
        reader: Arc<R>,
        archive: Archive<Arc<R>>,
        script_endings: &[&str],
        check: impl FnOnce(&ProjectSettings, &Description) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        let names: Vec<_> = archive.files().map(|(name, _)| name).collect();
        let file = ProjectSettings::FILE;
        let bytes = Name::new(file).and_then(|name| archive.read(&name, MAX_SETTINGS_BYTES));
        let settings: ProjectSettings =
            project::parse(&bytes.map_err(|error| error_in(file, error))?)?;
        let description = describe(&settings, &names)?;
        check(&settings, &description)?;
        let is_known = |name: &str| {
            let (folder, _) = name.split_once('/').unwrap_or_default();
            LICENSES.contains(&name)
                || name == GAME_SETTINGS
                || FontFile::new(name).is_some()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SCRIPTS: &[&str] = &["script"];
    const MAP: (&str, &[u8]) = ("maps/a.map", b"");

    fn settings(name: &str, more: &str) -> Vec<u8> {
        let text = format!(
            "format = 1\nname = \"{name}\"\nversion = \"1.0.0\"\nauthor = \"b\"\n\
             license = \"c\"\nstart_map = \"maps/a.map\"\n{more}"
        );
        match more.contains("engine") {
            true => text.into(),
            false => format!("engine = \"0.1.0\"\n{text}").into(),
        }
    }

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut files = files.to_vec();
        files.sort();
        let names: Vec<_> = files.iter().map(|(n, _)| Name::new(n).unwrap()).collect();
        let files = names
            .iter()
            .zip(&files)
            .map(|(n, (_, b))| (n, Ok(b.to_vec())));
        pack(files, u64::MAX).unwrap()
    }

    /// What a download with these settings and files is refused for, if it is.
    fn refusal(more: &str, files: &[(&str, &[u8])]) -> Option<String> {
        let own = settings("a", more);
        let bytes = zip(&[&[(ProjectSettings::FILE, &own[..]), MAP], files].concat());
        let length = bytes.len() as u64;
        let opened = Content::check_download(Arc::new(bytes), length, SCRIPTS);
        opened.err().map(|error| error.to_string())
    }

    #[test]
    fn a_download_from_a_stranger_gets_every_check_of_a_package() {
        let package = |name: &str, more: &str, files: &[(&str, &[u8])]| {
            let own = settings(name, more);
            zip(&[&[(ProjectSettings::FILE, &own[..]), MAP], files].concat())
        };
        let b = package("b", "", &[]);
        let needs_c = package("b", "packages = { c = \"1.0.0\" }", &[]);
        let new = package("b", "engine = \"999.0.0\"", &[]);
        let odd = package("b", "", &[("derived/a.asset", b"")]);
        let c = package("c", "", &[]);
        let large = vec![0; MAX_FILE_BYTES + 1];
        let (none, with_b) = ("", "packages = { b = \"1.0.0\" }");
        let many: String = (0..=MAX_PACKAGES)
            .map(|i| format!("p{i} = \"1.0.0\"\n"))
            .collect();
        let file = "packages/b.package";

        assert_eq!(refusal(with_b, &[(file, &b)]), None);
        let both = "packages = { b = \"1.0.0\", c = \"1.0.0\" }";
        let files: [(&str, &[u8]); 2] = [(file, &needs_c), ("packages/c.package", &c)];
        assert_eq!(refusal(both, &files), None);

        for (more, files, expected) in [
            (
                none,
                &[("derived/a.asset", &b""[..])][..],
                "derived/a.asset: can't",
            ),
            // An icon can have any folder.
            (
                "icon = \"derived/a.png\"",
                &[("derived/a.png", b"")],
                "derived/a.png: can't",
            ),
            (none, &[("textures/a.exe", b"")], "not a kind of file"),
            (none, &[("a.exe", b"")], "not in a folder"),
            (none, &[("maps/A.map", b"")], "upper and lower case"),
            (none, &[("maps/b.map", &large)], "larger than"),
            ("engine = \"999.0.0\"", &[], "needs Isotope 999.0.0"),
            (with_b, &[], "packages/b.package"),
            (with_b, &[(file, &c)], "is another package"),
            (with_b, &[(file, &b[1..])], "packages/b.package"),
            (with_b, &[(file, &odd)], "derived/a.asset"),
            (with_b, &[(file, &new)], "needs Isotope 999.0.0"),
            (with_b, &[(file, &needs_c)], "needs the package \"c\" 1.0.0"),
            (
                with_b,
                &[(file, &b), ("packages/c.package", &c)],
                "does not name this package",
            ),
            (
                none,
                &[("packages/a.exe", b"")],
                "does not name this package",
            ),
            (&format!("[packages]\n{many}"), &[], "can use 64 packages"),
        ] {
            let error = refusal(more, files).unwrap_or_default();
            assert!(error.contains(expected), "{expected}: {error}");
        }
    }

    #[test]
    fn a_download_can_only_be_as_large_as_a_package() {
        let folder = std::env::temp_dir().join(format!("isotope-large-{}", std::process::id()));
        fs::create_dir_all(folder.join("maps")).unwrap();
        fs::write(folder.join(ProjectSettings::FILE), settings("a", "")).unwrap();
        fs::write(folder.join(MAP.0), MAP.1).unwrap();
        let built = build_download(&folder, SCRIPTS).unwrap();
        let size = built.bytes.len() as u64;
        assert!(build_download_within(&folder, SCRIPTS, size).is_ok());
        // Without room for a file, or only for the end of the list.
        for max in [10, size - 1] {
            let error = build_download_within(&folder, SCRIPTS, max).unwrap_err();
            let expected = format!("the download: is larger than {max} bytes");
            assert_eq!(error.to_string(), expected);
        }

        let path = folder.join("large");
        let file = File::create_new(&path).unwrap();
        file.set_len(MAX_BYTES + 1).unwrap();
        let opened = Content::open_download(File::open(&path).unwrap(), SCRIPTS);
        let error = opened.err().unwrap().to_string();
        assert!(error.starts_with("the download: is larger"), "{error}");
        fs::remove_dir_all(folder).unwrap();
    }
}
