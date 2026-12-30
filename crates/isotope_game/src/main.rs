// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The game. Alone, it runs its own server inside; with `--connect` it joins one.

use content::Maps;
use isotope_game::{MODULES, Options, start};
use platform_api::{Platform, WindowOptions};
use project::{MachineSettings, PlayerSettings};
use std::error::Error;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

/// `crates/modules/tests/licenses.rs` writes this file.
const LICENSES: &str = include_str!("../licenses.txt");

const HELP: &str = "\
isotope-game [options]

  --connect HOST[:PORT][#FINGERPRINT]
                         join a server instead of playing alone. The server shows
                         the fingerprint of its key when it starts. With it, you
                         can be sure to reach that server the first time too
  --project FOLDER       play the game in this folder instead of the built-in one
  --map NAME             the map to play alone, such as maps/start.map in a project
                         (default: the one that opens first)
  --renderer NAME        use only this renderer (default: the one in machine.toml,
                         or else the first that works)
  --licenses             show the licenses of everything in this program

Click to look around, Esc to free the mouse. W A S D move, Space jumps,
Control ducks, Shift walks, E uses what you look at, V changes the camera. F3
shows frame times and the position. F11 or Alt+Enter switches full screen; on macOS, it is
Control+Command+F.";

#[derive(Default)]
struct Arguments {
    connect: Option<String>,
    project: Option<String>,
    map: Option<String>,
    renderer: Option<String>,
}

enum Asked {
    /// Only to print this.
    Text(&'static str),
    Play(Arguments),
}

fn arguments(mut args: impl Iterator<Item = String>) -> Result<Asked, String> {
    let mut options = Arguments::default();
    while let Some(name) = args.next() {
        let place = match name.as_str() {
            "--connect" => &mut options.connect,
            "--project" => &mut options.project,
            "--map" => &mut options.map,
            "--renderer" => &mut options.renderer,
            "--help" => return Ok(Asked::Text(HELP)),
            "--licenses" => return Ok(Asked::Text(LICENSES)),
            _ => return Err(format!("unknown option {name:?}\n\n{HELP}")),
        };
        *place = Some(args.next().ok_or(format!("{name} needs a value"))?);
    }
    Ok(Asked::Play(options))
}

/// Adds the project, and the settings of the player and this computer.
fn options(arguments: Arguments) -> Result<Options, project::Error> {
    let names = modules::names(MODULES);
    let folder = arguments.project.map(PathBuf::from);
    let project = folder.map(|folder| project::open(&folder, &names));
    let user_folder = project::user_folder();
    let (player, machine) = match &user_folder {
        Some(folder) => (project::load(folder)?, project::load(folder)?),
        None => (PlayerSettings::default(), MachineSettings::default()),
    };
    Ok(Options {
        connect: arguments.connect,
        user_folder,
        maps: Maps {
            project: project.transpose()?,
        },
        map: arguments.map,
        renderer: arguments
            .renderer
            .or(machine.renderer.map(|name| name.to_string())),
        player,
    })
}

fn run(arguments: Arguments, diagnostics: &diagnostics::Diagnostics) -> Result<(), Box<dyn Error>> {
    let options = options(arguments)?;
    let mut registry = modules::assemble(MODULES)?;
    let platform: Box<dyn Platform> = registry.take()?;
    let facts = diagnostics.clone();
    let mut client = start(&mut registry, options, move |renderer| {
        let name = format!("{} ({})", renderer.backend, renderer.device);
        facts.set_fact("renderer", name);
    })?;
    let window = WindowOptions {
        title: "Isotope".into(),
        width: 1280,
        height: 720,
    };
    platform.run(window, &mut client)?;
    Ok(())
}

fn play() -> Result<(), Box<dyn Error>> {
    let arguments = match arguments(std::env::args().skip(1))? {
        Asked::Text(text) => return Ok(writeln!(std::io::stdout(), "{text}")?),
        Asked::Play(arguments) => arguments,
    };
    let diagnostics = diagnostics::init(diagnostics::Config {
        program: "isotope-game",
        version: env!("CARGO_PKG_VERSION"),
        directory: "logs".into(),
        console: "info",
    })?;
    run(arguments, &diagnostics).inspect_err(|error| tracing::error!(%error, "stopped"))
}

fn main() -> ExitCode {
    match play() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
