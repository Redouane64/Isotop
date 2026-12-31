// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The command that makes programs of a project, for people who only want to play.

use crate::command_line::wrong;
use crate::maps::{Quality, load_parts};
use crate::packs::{PackedFile, build_checked, mistake_in, script_endings};
use assets::{Assets, EntryKind, Folder, Name, Source, Texture};
use commands::{Command, Context, Error};
use game_client::loading::Contents;
use map_build::Settings;
use packages::{Content, Purpose, build_content, in_package};
use programs::{Kind, Look, MAX_PROGRAM_BYTES, Program};
use project::{FolderFile, FolderName, Warning, Workspace};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use std::sync::Arc;

/// Files in the folder with the ready-made programs, and things in one with maps.
const MAX_FILES: usize = 10_000;
/// How programs for Windows, Linux and macOS start.
const STARTS: [&[u8]; 3] = [b"MZ", b"\x7fELF", b"\xCF\xFA\xED\xFE"];

/// `crates/modules/tests/licenses.rs` writes these files.
const GAME_LICENSES: &str = include_str!("../../isotope_game/licenses.txt");
const SERVER_LICENSES: &str = include_str!("../../isotope_server/licenses.txt");

pub fn commands() -> [Command; 1] {
    [Command::changes_project(
        "export-game",
        "Makes a program of a project for Windows, Linux or macOS, which people can play without \
         Isotope. Compiles nothing: it needs the ready-made isotope-game for that system. Can \
         take minutes, because it calculates the light of all maps.",
        export_game,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ExportGame {
    /// Name of the project's folder.
    folder: String,
    /// The new folder for the program, such as my-game-linux. Never replaces one.
    output: String,
    /// Where the game will run. On this computer's system unless given.
    #[serde(default)]
    system: Option<System>,
    /// Makes the dedicated server instead of the game.
    #[serde(default)]
    server: bool,
    /// A folder with ready-made programs, whatever their files are called. The one
    /// with this editor unless given.
    #[serde(default)]
    programs: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum System {
    Windows,
    Linux,
    MacOs,
}

impl System {
    fn here() -> Option<Self> {
        match std::env::consts::OS {
            "windows" => Some(Self::Windows),
            "linux" => Some(Self::Linux),
            "macos" => Some(Self::MacOs),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::MacOs => "macOS",
        }
    }

    fn runs(self, program: &Program) -> bool {
        let own = match self {
            Self::Windows => programs::System::Windows,
            Self::Linux => programs::System::Linux,
            Self::MacOs => programs::System::MacOs,
        };
        program.system == own
    }
}

#[derive(Serialize, JsonSchema)]
struct Exported {
    /// The new folder.
    output: String,
    /// The system that the program is for.
    system: System,
    /// What is in the new folder.
    files: Vec<PackedFile>,
    /// What the program holds of the project, sorted by name. The files in `derived`
    /// are the finished light of the maps.
    content: Vec<PackedFile>,
    /// Files in the folders of the project that are not in the program, because the
    /// engine does not read them.
    left_out: Vec<String>,
    /// What to do before giving the program to others.
    warnings: Vec<Warning>,
}

fn export_game(context: &mut Context, input: ExportGame) -> Result<Exported, Error> {
    let ExportGame {
        folder,
        output,
        system,
        server,
        programs,
    } = input;
    let system = system.or_else(System::here);
    let system = system.ok_or_else(|| wrong("system", "windows, linux or macos", "nothing"))?;
    let (kind, purpose, licenses) = match server {
        true => (Kind::Server, Purpose::Server, SERVER_LICENSES),
        false => (Kind::Game, Purpose::Game, GAME_LICENSES),
    };
    let workspace = context.get::<Workspace>()?;
    workspace.check_new_folder("output", &output)?;
    let packed = build_checked(workspace, &folder)?;
    let own = packed.package;
    let program = find_program(workspace, programs.as_deref(), kind, system)?;

    let in_folder = |error| in_package(error, &folder);
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let script_endings = script_endings(&mut registry);
    let (project, files) = workspace.open_files(&folder)?;
    let settings = &project.settings;
    let (icon, light) = match server {
        true => (None, Vec::new()),
        false => {
            let icon = settings.icon.as_deref();
            // As the program will read it, but not reduced to the size of textures in maps.
            let importers = registry.take().unwrap_or_default();
            let assets = Assets::new(vec![Box::new(files.clone())], importers, None);
            let icon = icon.map(|name| read_icon(&assets, name)).transpose();
            (icon.map_err(in_folder)?, light(context, &folder)?)
        }
    };
    let content = build_content(&files, &own, &script_endings, purpose, light);
    let content: Arc<[u8]> = content.map_err(in_folder)?.into();
    let opened = Content::from_bytes(content.clone(), &script_endings).map_err(in_folder)?;

    let name = &own.description.name;
    // Only the longest names have no room for the word.
    let server_name = FolderName::new(&format!("{} server", &**name)).filter(|_| server);
    let look = Look {
        file: server_name.as_ref().unwrap_or(name),
        title: &settings.name,
        version: &settings.version,
        author: &settings.author,
        icon: icon.as_ref(),
    };
    let made = programs::attach(&program.bytes, &content, &look);
    let made = made.map_err(|error| mistake_in(&program.file, error.into()))?;
    let licenses = format!("{licenses}{}", opened.credits());
    let mut files: Vec<_> = made
        .iter()
        .map(|file| FolderFile {
            path: &file.path,
            bytes: &file.bytes,
            is_executable: file.executable,
        })
        .collect();
    files.push(FolderFile {
        path: "LICENSES.txt",
        bytes: licenses.as_bytes(),
        is_executable: false,
    });
    workspace.write_new_folder("output", &output, &files)?;

    let mut warnings = Vec::new();
    if cfg!(windows) && system != System::Windows {
        let program = files.iter().find(|file| file.is_executable);
        warnings.push(Warning {
            file: format!("{output}/{}", program.map_or("", |file| file.path)),
            line: None,
            message: format!(
                "Windows can't store that {} may run this program",
                system.name()
            ),
            fix: Some(format!(
                "run `chmod +x` on it on {0} before you pack it for others, or export on {0}",
                system.name()
            )),
        });
    }
    let listed = |name: &str, bytes| PackedFile {
        name: name.into(),
        bytes,
    };
    let sizes = files.iter();
    let sizes = sizes.map(|file| listed(file.path, file.bytes.len() as u64));
    Ok(Exported {
        output,
        system,
        files: sizes.collect(),
        content: opened
            .files()
            .map(|(name, bytes)| listed(name.as_str(), bytes))
            .collect(),
        left_out: packed.left_out,
        warnings,
    })
}

fn read_icon(assets: &Assets, name: &str) -> Result<Texture, project::Error> {
    let icon = assets.load::<Texture>(name);
    if let Some(error) = icon.problem() {
        return Err(mistake_in(name, error));
    }
    let icon = Arc::unwrap_or_clone(icon.get());
    match programs::window_icon(&icon) {
        Ok(_) => Ok(icon),
        Err(mistake) => Err(mistake_in(name, mistake.into())),
    }
}

/// The files that spare players the time to calculate the light of the maps.
fn light(context: &Context, folder: &str) -> Result<Vec<(Name, Vec<u8>)>, Error> {
    let (maps, mut registry) = load_parts(context, Some(folder))?;
    let format = registry.take().map_err(Error::failed)?;
    let physics = registry.take().map_err(Error::failed)?;
    let assets = maps.assets(registry.take().unwrap_or_default());
    let settings: Settings = Quality::Full.into();
    let mut names = Vec::new();
    if let Some(project) = &maps.project {
        find_maps(project.files(), "maps", &mut names).map_err(|error| error.inside(folder))?;
    }
    let light = names.iter().map(|name| {
        let map = maps.load(format, physics, &assets, name)?.map;
        let contents = Contents::load(&map, &assets, settings, |_| true);
        let contents = contents.map_err(|error| project::Error {
            file: name.clone(),
            line: None,
            message: error,
            fix: None,
        })?;
        Ok(contents.light_file(&map, settings))
    });
    let light: Result<_, project::Error> = light.collect();
    Ok(light.map_err(|error| error.inside(folder))?)
}

/// Adds all maps in this folder, also those of packages.
fn find_maps(
    files: &dyn Source,
    folder: &str,
    found: &mut Vec<String>,
) -> Result<(), project::Error> {
    let entries = Name::new(folder).and_then(|name| files.list(&name, MAX_FILES));
    for entry in entries.map_err(|error| mistake_in(folder, error))? {
        let path = format!("{folder}/{}", entry.name);
        match entry.kind {
            EntryKind::Folder => find_maps(files, &path, found)?,
            EntryKind::File if path.to_ascii_lowercase().ends_with(".map") => found.push(path),
            _ => {}
        }
    }
    Ok(())
}

struct Found {
    /// What errors call it.
    file: String,
    bytes: Vec<u8>,
}

/// Looks for the ready-made program in this folder, or in that of the editor.
fn find_program(
    workspace: &Workspace,
    folder: Option<&str>,
    kind: Kind,
    system: System,
) -> Result<Found, Error> {
    let wanted = match kind {
        Kind::Game => "isotope-game",
        Kind::Server => "isotope-server",
    };
    let this = env!("CARGO_PKG_VERSION");
    let failed = |file: Option<&str>, message: String, fix: String| Error::Failed {
        message,
        file: file.map(String::from),
        line: None,
        fix: Some(fix),
    };
    let own = || {
        let editor = std::env::current_exe()?.canonicalize()?;
        Folder::open(editor.parent().unwrap_or(&editor))
    };
    let (names, own) = match folder {
        Some(folder) => (workspace.list_files("programs", folder, MAX_FILES)?, None),
        None => {
            let own = own().map_err(|error| Error::failed(error.kind()))?;
            // There can be anything else beside it.
            let dir = own.dir().and_then(|dir| dir.read_dir("."));
            let dir = dir.map_err(|error| Error::failed(error.kind()))?;
            let names = dir.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
            let mut names: Vec<_> = names.filter(|name| name.starts_with(wanted)).collect();
            names.sort();
            (names, Some(own))
        }
    };

    let mut found: Option<Found> = None;
    let mut reason = String::new();
    for name in names {
        let (file, open) = match (folder, &own) {
            (Some(folder), _) => {
                let file = format!("{folder}/{name}");
                let open = workspace.open_file("programs", &file)?;
                (file, Some(open))
            }
            (None, own) => {
                let own = own.as_ref();
                let open = own.and_then(|own| own.open_file(&own.find(&name).ok()?).ok());
                (name, open)
            }
        };
        let Some(bytes) = open.and_then(read_program) else {
            continue;
        };
        let program = match programs::inspect(&bytes) {
            Ok(program) => program,
            Err(mistake) => {
                reason = format!(". {file} {mistake}");
                continue;
            }
        };
        if program.kind != kind || !system.runs(&program) {
            continue;
        }
        if program.engine != this {
            let message = format!(
                "comes from Isotope {}, and this editor from {this}",
                program.engine
            );
            let fix = format!("use the {wanted} of Isotope {this}");
            return Err(failed(Some(&file), message, fix));
        }
        if let Some(other) = &found {
            let message = format!(
                "{} is also an {wanted} for {}, perhaps for another processor",
                other.file,
                system.name()
            );
            let fix = "leave only one of them in the folder, or name another with --programs";
            return Err(failed(Some(&file), message, fix.into()));
        }
        found = Some(Found { file, bytes });
    }
    found.ok_or_else(|| {
        let system = system.name();
        let place = folder.unwrap_or("the folder of this editor");
        failed(
            None,
            format!("there is no {wanted} for {system} in {place}{reason}"),
            format!(
                "put the {wanted} of Isotope {this} for {system} into a folder, and name the \
                 folder with --programs"
            ),
        )
    })
}

/// The bytes of a file that starts as a program does.
fn read_program(file: File) -> Option<Vec<u8>> {
    let mut file = file.take(MAX_PROGRAM_BYTES as u64 + 1);
    let mut bytes = Vec::new();
    (&mut file).take(4).read_to_end(&mut bytes).ok()?;
    if !STARTS.iter().any(|start| bytes.starts_with(start)) {
        return None;
    }
    file.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
