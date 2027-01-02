// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What makes up a game, and the settings in it. `docs/projects.md` describes both.
//! It is a folder, or whatever else [`assets::Source`] can read.
//!
//! A project can come from a stranger: opening one never reads outside its
//! folder, even while another program swaps files in it for links.

mod commands;
mod copies;
mod create;
mod files;
mod fonts;
mod groups;
mod history;
mod last_view;
mod maps;
mod names;
mod own_files;
mod packages;
mod private;
mod settings;
mod values;
mod window_layout;
mod workspace;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::ErrorKind;
use std::path::Path;

use assets::{Folder, Name, Source, Sources};

use packages::Part;

pub use commands::{Warning, commands};
pub use copies::{CopiedFile, MAX_COPIED_BYTES, MAX_COPIED_FILES};
pub use create::{FolderFile, NewProject, create};
pub use fonts::{FontFile, MAX_FONTS};
pub use history::{FileKind, NewText, Step, revision};
pub use last_view::LastView;
pub use names::{FindUses, Use, Uses};
pub use own_files::{lock_folder, replace_file, replace_private_file};
pub use packages::{
    FindPackages, PACKAGES, UsedPackage, is_from_package, package_file, split_package,
};
pub use private::{Writer, make_folder};
pub use settings::{
    Budget, ConsoleSettings, HARD_LIMIT, MAX_BYTES as MAX_SETTINGS_BYTES, MachineSettings,
    ModelBudgets, ModelType, Play, PlayerSettings, ProjectSettings, SettingsFile, cache_folder,
    game_folder, line_at, load, parse, user_folder,
};
pub use values::{
    Checked, FilePath, FolderName, GroupPath, Line, MAX_MAP_PATH, MapPath, ModelPath, Number,
    PicturePath, ProgramPath, Rule, ShortName, ShortText, Version, number_within,
};
pub use window_layout::{SizedPart, WindowLayout, WindowPart};
pub use workspace::{NewFile, Workspace};

/// Where each kind of file belongs. A missing folder is an empty one, because
/// Git does not keep empty folders.
pub const FOLDERS: [&str; 14] = [
    "maps",
    "groups",
    "materials",
    "surfaces",
    "models",
    "textures",
    "sounds",
    "music",
    "scripts",
    "item-scripts",
    "view-scripts",
    "menus",
    "controls",
    "texts",
];

/// Files in the folder for scripts. They share their memory, and each needs some
/// before it does anything.
pub const MAX_SCRIPTS: usize = 128;
/// The same for the scripts of items.
pub const MAX_ITEM_SCRIPTS: usize = 64;
/// The same for view scripts. Every picture waits for them.
const MAX_VIEW_SCRIPTS: usize = 16;
/// Projects from before item scripts have it.
const NO_LONGER_READ: &str = "weapons";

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

/// The text of any error for whoever started the program. If it is an [`Error`], what to
/// do about it follows on a line of its own.
pub fn explain(error: &(dyn std::error::Error + 'static)) -> String {
    let fix = error
        .downcast_ref()
        .and_then(|error: &Error| error.fix.as_ref());
    match fix {
        Some(fix) => format!("{error}\nfix: {fix}"),
        None => error.to_string(),
    }
}

/// A project whose settings are valid and whose start map exists.
#[derive(Clone, Debug)]
pub struct Project {
    /// All `parts` as one.
    files: Sources,
    /// Its own files, and then its packages in the order of their names.
    parts: Vec<Part>,
    pub settings: ProjectSettings,
    /// The name and the line of each camera in the settings.
    cameras: Option<Vec<(String, usize)>>,
}

/// Opens the project in `folder`. `modules` are the names of those built into
/// the program, which must include all that the project needs. Refuses one that
/// needs packages, which [`open_with`] can find.
pub fn open(folder: &Path, modules: &[&str]) -> Result<Project, Error> {
    open_with(folder, modules, &packages::none)
}

/// The same for a program that can read packages.
pub fn open_with(
    folder: &Path,
    modules: &[&str],
    packages: &FindPackages,
) -> Result<Project, Error> {
    open_files(&find_folder(folder)?, None, modules, packages)
}

fn find_folder(folder: &Path) -> Result<Folder, Error> {
    let file = ProjectSettings::FILE;
    Folder::open(folder).map_err(|error| match error.kind() {
        ErrorKind::NotFound => Error::new(file, None, "the project folder does not exist")
            .with_fix("correct the name of the folder, or make a project with create-project"),
        _ => Error::new(file, None, reason(&error)),
    })
}

/// As it would be if it had the file `changed`.
fn open_files(
    files: &Folder,
    changed: Option<files::Changed>,
    modules: &[&str],
    packages: &FindPackages,
) -> Result<Project, Error> {
    let mut own: Vec<Box<dyn Source>> = vec![Box::new(files.clone())];
    if let Some(changed) = changed {
        own.insert(0, Box::new(changed));
    }
    let own = Sources::new(own);
    let packages = packages(files, &read_settings(&own)?)?;
    let project = open_from(Box::new(own), packages, modules)?;
    let dir = files.dir();
    let dir = dir.map_err(|error| Error::new(ProjectSettings::FILE, None, reason(&error)))?;
    for name in FOLDERS {
        match files.find(name) {
            Ok(place) if !dir.is_dir(&place) => {
                return Err(Error::new(name, None, "is not a folder"));
            }
            Ok(_) | Err(assets::Error::Missing) => {}
            Err(error) => return Err(in_file(name, error)),
        }
    }
    Ok(project)
}

/// The settings in the folder of a project, which may not open for other reasons.
pub fn read_settings(files: &dyn Source) -> Result<ProjectSettings, Error> {
    parse(&read_settings_file(files)?)
}

fn read_settings_file(files: &dyn Source) -> Result<Vec<u8>, Error> {
    let file = ProjectSettings::FILE;
    let bytes = Name::new(file).and_then(|name| files.read(&name, settings::MAX_BYTES));
    bytes.map_err(|error| match error {
        assets::Error::Missing => in_file(file, error)
            .with_fix("name the folder with this file, or make a project with create-project"),
        _ => in_file(file, error),
    })
}

/// Opens a project that need not be a folder, such as one that is built into the
/// program. Its `own` files win over those of its packages, and an earlier package
/// over a later one.
pub fn open_from(
    own: Box<dyn Source>,
    packages: Vec<UsedPackage>,
    modules: &[&str],
) -> Result<Project, Error> {
    let bytes = read_settings_file(&*own)?;
    let settings: ProjectSettings = parse(&bytes)?;
    let file = ProjectSettings::FILE;
    for UsedPackage {
        name,
        modules: needed,
        ..
    } in &packages
    {
        if let Some(module) = needed.iter().find(|module| !modules.contains(&&***module)) {
            let message = format!("this program has no module {:?}", &**module);
            let file = package_file(name);
            return Err(Error::new(&file, None, message).with_fix("remove the package"));
        }
    }
    let parts = packages::parts(own, packages);
    let all = parts.iter().map(|part| Box::new(part.files.clone()) as _);
    let files = Sources::new(all.collect());
    let read = |name: &str, max| Name::new(name).and_then(|name| files.read(&name, max));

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
        let name: &str = map.get_ref();
        let real = Name::new(name).ok().and_then(|name| files.real_name(&name));
        at(map.span(), format!("{name:?}: {error}")).with_fix(match real {
            Some(real) => format!("the file is called {real:?}: {}", names::SAME_CASE),
            None => "name a map that is in the maps folder".into(),
        })
    })?;
    Ok(Project {
        files,
        parts,
        settings,
        cameras,
    })
}

impl Project {
    /// The cameras that players can choose from, starting with the first, or
    /// `None` if the settings leave that open. `known` are the names of those that
    /// the program has.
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

    /// A file directly in the project, such as `settings.toml`, never that of a package.
    /// `None` if it is missing.
    pub fn read_own(&self, name: &str, max: usize) -> Result<Option<Vec<u8>>, Error> {
        let own = self.parts.iter().find(|part| part.package.is_none());
        let Some(own) = own else {
            return Ok(None);
        };
        match Name::new(name).and_then(|name| own.files.read(&name, max)) {
            Err(assets::Error::Missing) => Ok(None),
            found => found.map(Some).map_err(|error| in_file(name, error)),
        }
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
        found.map_err(|error| match error {
            assets::Error::Missing => in_file(&name, error).with_fix(NO_MAP),
            error => in_file(&name, error),
        })
    }

    /// The name and text of each file in the folder for scripts, and what is wrong
    /// with the others. Its own come first, and then those of each package, in the
    /// order of their names. A file of a package has a name such as
    /// `packages/props.package/scripts/lamp.script`, which [`is_from_package`] knows.
    /// Names that start with a dot are left out.
    pub fn read_scripts(&self, max_bytes: usize) -> (Vec<(String, String)>, Vec<Error>) {
        self.read_folder("scripts", MAX_SCRIPTS, max_bytes, text)
    }

    /// The same for the scripts of items that players hold.
    pub fn read_item_scripts(&self, max_bytes: usize) -> (Vec<(String, String)>, Vec<Error>) {
        self.read_folder("item-scripts", MAX_ITEM_SCRIPTS, max_bytes, text)
    }

    /// The same for the scripts that run in the game of each player.
    pub fn read_view_scripts(&self, max_bytes: usize) -> (Vec<(String, String)>, Vec<Error>) {
        self.read_folder("view-scripts", MAX_VIEW_SCRIPTS, max_bytes, text)
    }

    /// Says so if it has files of its own in a folder that Isotope once read.
    pub fn unread_folder(&self) -> Option<Error> {
        let own = self.parts.iter().find(|part| part.package.is_none())?;
        // One is enough to know. More are an error.
        let is_empty = matches!(own.list(NO_LONGER_READ, 1), Ok(files) if files.is_empty());
        let message = "Isotope no longer reads this folder, because scripts now say what items \
            do, as docs/item-scripts.md explains";
        (!is_empty).then(|| Error::new(NO_LONGER_READ, None, message))
    }

    fn read_folder<T>(
        &self,
        folder: &str,
        max_files: usize,
        max_bytes: usize,
        convert: fn(Vec<u8>) -> Result<T, String>,
    ) -> (Vec<(String, T)>, Vec<Error>) {
        let (mut files, mut errors) = (Vec::new(), Vec::new());
        let mut found = BTreeSet::new();
        for part in &self.parts {
            let is_own = part.package.is_none();
            let fail = |message| Error::new(&part.place(folder), None, message);
            let mut names = match part.names_in(folder, max_files) {
                Ok(names) => names,
                Err(message) => {
                    errors.push(fail(message));
                    // Those of the packages could take the place of its own.
                    if is_own {
                        break;
                    }
                    continue;
                }
            };
            names.retain(|name| !found.contains(name));
            if found.len() + names.len() > max_files {
                let message = format!(
                    "a project can have {max_files} files there, together with those of its \
                     packages, and these are too many"
                );
                errors.push(fail(message));
                continue;
            }
            for name in &names {
                let bytes = Name::new(name).and_then(|name| part.files.read(&name, max_bytes));
                let shown = part.place(name);
                match bytes.map_err(|error| error.to_string()).and_then(convert) {
                    Ok(file) => files.push((shown, file)),
                    Err(message) => {
                        errors.push(Error::new(&shown.escape_debug().to_string(), None, message));
                    }
                }
            }
            found.extend(names);
        }
        (files, errors)
    }

    /// Everything directly in one of its folders, such as `textures/brick.png`,
    /// sorted. Names that start with a dot are left out. The project and each of its
    /// packages can have `max` files there.
    pub fn names_in(&self, folder_name: &str, max: usize) -> Result<Vec<String>, String> {
        Ok(self.files_in(folder_name, max)?.into_keys().collect())
    }

    /// The same, each with the package that it comes from, or `None` if it is the
    /// project's own.
    pub fn files_in(
        &self,
        folder_name: &str,
        max: usize,
    ) -> Result<BTreeMap<String, Option<&FolderName>>, String> {
        let mut files = BTreeMap::new();
        for part in &self.parts {
            for name in part.names_in(folder_name, max)? {
                files.entry(name).or_insert(part.package.as_ref());
            }
        }
        Ok(files)
    }

    /// The package that a file comes from. `None` if it is the project's own, or if
    /// there is none.
    pub fn package_of(&self, name: &str) -> Option<&FolderName> {
        let name = Name::new(name).ok()?;
        // However little of it may be read, a file that is there is never missing.
        let is_there = |part: &&Part| part.files.read(&name, 0) != Err(assets::Error::Missing);
        self.parts.iter().find(is_there)?.package.as_ref()
    }

    /// Its files, by name.
    pub fn files(&self) -> &Sources {
        &self.files
    }
}

/// What to do without a map.
const NO_MAP: &str = "use a map that list-maps names, or make it with create-map";

fn in_file(name: &str, error: assets::Error) -> Error {
    Error::new(name, None, error.to_string())
}

fn text(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| "is not text in UTF-8".into())
}

/// The system's own message can hold more than the kind says, such as a path.
fn reason(error: &std::io::Error) -> String {
    error.kind().to_string()
}
