// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What makes up a game, and the settings in it. `docs/projects.md` describes both.
//! It is a folder, or whatever else [`assets::Source`] can read.
//!
//! A project can come from a stranger: opening one never reads outside its
//! folder. This holds for a folder that stays as it is: a program that swaps
//! files for links at the same time already runs on this computer.

mod commands;
mod create;
mod last_view;
mod maps;
mod private;
mod settings;
mod values;
mod window_layout;
mod workspace;

use std::fmt;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use assets::{Entry, Folder, Name, Source, Sources};

pub use commands::commands;
pub use create::{NewProject, create};
pub use last_view::LastView;
pub use maps::{Step, revision};
pub use settings::{
    Budget, HARD_LIMIT, MachineSettings, ModelBudgets, ModelType, PlayerSettings, ProjectSettings,
    SettingsFile, cache_folder, load, parse, user_folder,
};
pub use values::{
    Checked, FolderName, Line, MAX_MAP_PATH, MapPath, ModelPath, Number, Rule, Version,
    number_within,
};
pub use window_layout::{SizedPart, WindowLayout, WindowPart};
pub use workspace::{NewFile, Workspace};

/// Where each kind of file belongs. A missing folder is an empty one, because
/// Git does not keep empty folders.
pub const FOLDERS: [&str; 9] = [
    "maps",
    "materials",
    "models",
    "textures",
    "sounds",
    "music",
    "scripts",
    "view-scripts",
    "weapons",
];

/// Files in the folder for scripts. They share their memory, and each needs some
/// before it does anything.
pub const MAX_SCRIPTS: usize = 128;
/// The same for view scripts. Every picture waits for them.
const MAX_VIEW_SCRIPTS: usize = 16;
/// Files in the folder for weapons.
const MAX_WEAPONS: usize = 128;

/// Something wrong with a file, in words for whoever wrote it.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    /// From the project folder. Never a full path, which could name a person.
    pub file: String,
    pub line: Option<usize>,
    pub message: String,
    /// What to do about it, if that is known.
    pub fix: Option<String>,
}

impl Error {
    fn new(file: &str, line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            line,
            message: message.into(),
            fix: None,
        }
    }

    fn with_fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "{}, line {line}: {}", self.file, self.message),
            None => write!(f, "{}: {}", self.file, self.message),
        }
    }
}

impl std::error::Error for Error {}

/// A project whose settings are valid and whose start map exists.
#[derive(Debug)]
pub struct Project {
    files: Sources,
    pub settings: ProjectSettings,
    /// The name and the line of each camera in the settings.
    cameras: Option<Vec<(String, usize)>>,
}

/// Opens the project in `folder`. `modules` are the names of those built into
/// the program, which must include all that the project needs.
pub fn open(folder: &Path, modules: &[&str]) -> Result<Project, Error> {
    let file = ProjectSettings::FILE;
    let fail = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound => Error::new(file, None, "the project folder does not exist")
            .with_fix("correct the name of the folder, or make a project with create-project"),
        _ => Error::new(file, None, reason(&error)),
    };
    let folder = folder.canonicalize().map_err(fail)?;
    let files = Folder::open(&folder).map_err(fail)?;
    let project = open_from(vec![Box::new(files)], modules)?;
    for name in FOLDERS {
        match resolve(&folder, name) {
            Ok(path) if !path.is_dir() => return Err(Error::new(name, None, "is not a folder")),
            Err(Problem::Other(message)) => return Err(Error::new(name, None, message)),
            Ok(_) | Err(Problem::Missing) => {}
        }
    }
    Ok(project)
}

/// Opens a project that is not only a folder, such as one that is built into the
/// program. The first source that has a file wins, so the project itself comes
/// first, and what it uses after it.
pub fn open_from(sources: Vec<Box<dyn Source>>, modules: &[&str]) -> Result<Project, Error> {
    let files = Sources::new(sources);
    let read = |name: &str, max| Name::new(name).and_then(|name| files.read(&name, max));
    let file = ProjectSettings::FILE;
    let bytes = read(file, settings::MAX_BYTES);
    let bytes = bytes.map_err(|error| Error::new(file, None, error.to_string()))?;
    let settings: ProjectSettings = parse(&bytes)?;

    let at = |span: std::ops::Range<usize>, message| {
        Error::new(file, Some(settings::line_at(&bytes, span.start)), message)
    };
    for module in &settings.modules {
        let name: &str = module.get_ref();
        if !modules.contains(&name) {
            let message = format!("this program has no module {name:?}");
            let fix = match modules {
                [] => "remove it".into(),
                _ => format!("remove it, or use one of {}", modules.join(", ")),
            };
            return Err(at(module.span(), message).with_fix(fix));
        }
    }
    let cameras = match &settings.cameras {
        Some(cameras) if cameras.get_ref().is_empty() => {
            return Err(at(cameras.span(), "the game has no camera".into())
                .with_fix("name one, or remove the setting for first person only"));
        }
        Some(cameras) => {
            let mut named: Vec<(String, usize)> = Vec::new();
            for camera in cameras.get_ref() {
                let name = camera.get_ref().to_string();
                if named.iter().any(|(other, _)| *other == name) {
                    let message = format!("the camera {name:?} is there twice");
                    return Err(at(camera.span(), message).with_fix("remove one of them"));
                }
                named.push((name, settings::line_at(&bytes, camera.span().start)));
            }
            Some(named)
        }
        None => None,
    };
    let map = &settings.start_map;
    read(map.get_ref(), map_api::MAX_FILE_BYTES).map_err(|error| {
        at(map.span(), format!("{:?}: {error}", &**map.get_ref()))
            .with_fix("name a map that is in the maps folder")
    })?;
    Ok(Project {
        files,
        settings,
        cameras,
    })
}

impl Project {
    /// The cameras that players can choose from, starting with the first, or
    /// `None` if the settings leave that open. `known` are the names of those that
    /// the program has. A server has none and never asks.
    pub fn cameras(&self, known: &[&str]) -> Result<Option<Vec<&str>>, Error> {
        let Some(cameras) = &self.cameras else {
            return Ok(None);
        };
        for (name, line) in cameras {
            if !known.contains(&name.as_str()) {
                let message = format!("this program has no camera {name:?}");
                let error = Error::new(ProjectSettings::FILE, Some(*line), message);
                return Err(error.with_fix(format!("use one of {}", known.join(", "))));
            }
        }
        Ok(Some(
            cameras.iter().map(|(name, _)| name.as_str()).collect(),
        ))
    }

    /// The contents of the start map, for a map format to read.
    pub fn read_start_map(&self) -> Result<Vec<u8>, Error> {
        self.read_map(self.settings.start_map.get_ref())
    }

    /// The contents of any of its maps. The name can come from a stranger.
    pub fn read_map(&self, name: &str) -> Result<Vec<u8>, Error> {
        let max = map_api::MAX_FILE_BYTES;
        let name = MapPath::new(name).ok_or_else(|| {
            let name: String = name.chars().take(60).collect();
            Error::new(&name.escape_debug().to_string(), None, "is not a map")
                .with_fix(format!("name {}", MapPath::EXPECTED))
        })?;
        let found = Name::new(&name).and_then(|name| self.files.read(&name, max));
        found.map_err(|error| Error::new(&name, None, error.to_string()))
    }

    /// The name and text of each file in the folder for scripts, in the order of
    /// their names, and what is wrong with the others. Names that start with a
    /// dot are left out.
    pub fn read_scripts(&self, max_bytes: usize) -> (Vec<(String, String)>, Vec<Error>) {
        self.read_folder("scripts", MAX_SCRIPTS, max_bytes, text)
    }

    /// The same for the scripts that run in the game of each player.
    pub fn read_view_scripts(&self, max_bytes: usize) -> (Vec<(String, String)>, Vec<Error>) {
        self.read_folder("view-scripts", MAX_VIEW_SCRIPTS, max_bytes, text)
    }

    /// The same for the folder for weapons, but as bytes.
    pub fn read_weapons(&self, max_bytes: usize) -> (Vec<(String, Vec<u8>)>, Vec<Error>) {
        self.read_folder("weapons", MAX_WEAPONS, max_bytes, Ok)
    }

    fn read_folder<T>(
        &self,
        folder: &str,
        max_files: usize,
        max_bytes: usize,
        convert: fn(Vec<u8>) -> Result<T, String>,
    ) -> (Vec<(String, T)>, Vec<Error>) {
        let names = match self.names_in(folder, max_files) {
            Ok(names) => names,
            Err(message) => return (Vec::new(), vec![Error::new(folder, None, message)]),
        };
        let read = |name: &str| {
            let bytes = Name::new(name).and_then(|name| self.files.read(&name, max_bytes));
            convert(bytes.map_err(|error| error.to_string())?)
        };
        let (mut files, mut errors) = (Vec::new(), Vec::new());
        for name in names {
            match read(&name) {
                Ok(file) => files.push((name, file)),
                Err(message) => {
                    let name = name.escape_debug().to_string();
                    errors.push(Error::new(&name, None, message));
                }
            }
        }
        (files, errors)
    }

    /// Everything directly in one of its folders, such as `textures/brick.png`,
    /// sorted. Names that start with a dot are left out.
    pub fn names_in(&self, folder_name: &str, max: usize) -> Result<Vec<String>, String> {
        let entries = self.list(folder_name, max)?.into_iter();
        let names = entries.map(|entry| format!("{folder_name}/{}", entry.name));
        let mut names: Vec<_> = names.collect();
        names.sort();
        Ok(names)
    }

    /// A missing folder is an empty one.
    fn list(&self, folder: &str, max: usize) -> Result<Vec<Entry>, String> {
        match Name::new(folder).and_then(|folder| self.files.list(&folder, max)) {
            Err(assets::Error::Missing) => Ok(Vec::new()),
            entries => entries.map_err(|error| error.to_string()),
        }
    }

    /// Its files, by name.
    pub fn files(&self) -> &Sources {
        &self.files
    }
}

enum Problem {
    Missing,
    Other(String),
}

/// Follows links, and refuses to end outside the folder.
fn resolve(folder: &Path, path: &str) -> Result<PathBuf, Problem> {
    let found = folder.join(path).canonicalize();
    let found = found.map_err(|error| match error.kind() {
        ErrorKind::NotFound => Problem::Missing,
        _ => Problem::Other(reason(&error)),
    })?;
    if !found.starts_with(folder) {
        let message = "is a link to somewhere outside the project folder";
        return Err(Problem::Other(message.into()));
    }
    Ok(found)
}

fn find_file(folder: &Path, path: &str) -> Result<PathBuf, String> {
    match resolve(folder, path) {
        Ok(found) => Ok(found),
        Err(Problem::Missing) => Err("does not exist".into()),
        Err(Problem::Other(message)) => Err(message),
    }
    .and_then(|found| is_file(&found).map(|()| found))
}

/// Opening a pipe or a device could wait forever.
fn is_file(path: &Path) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(found) if found.is_file() => Ok(()),
        Ok(_) => Err("is not a file".into()),
        Err(error) => Err(reason(&error)),
    }
}

fn read_inside(folder: &Path, path: &str, max: usize) -> Result<Vec<u8>, Error> {
    let found = find_file(folder, path).map_err(|message| Error::new(path, None, message))?;
    read(&found, path, max)
}

fn text(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| "is not text in UTF-8".into())
}

/// `name` is what errors call the file.
fn read(path: &Path, name: &str, max: usize) -> Result<Vec<u8>, Error> {
    let fail = |message: String| Error::new(name, None, message);
    is_file(path).map_err(fail)?;
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(max as u64 + 1).read_to_end(&mut bytes))
        .map_err(|error| fail(reason(&error)))?;
    if bytes.len() > max {
        return Err(fail(format!("is larger than {max} bytes")));
    }
    Ok(bytes)
}

/// The system's own message can hold more than the kind says, such as a path.
fn reason(error: &std::io::Error) -> String {
    error.kind().to_string()
}
