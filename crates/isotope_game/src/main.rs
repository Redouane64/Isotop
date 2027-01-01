// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The game. Alone, it runs its own server inside; with `--connect` it joins one.

use assets::Texture;
use content::Maps;
use game_client::Client;
use isotope_game::{MODULES, Options, Shell, UntoldCrash, Visits};
use modules::Registry;
use packages::{Content, Downloads};
use platform_api::{Icon, Platform, WindowOptions};
use programs::{Attached, Kind, Marker};
use recordings::Recording;
use script_api::Languages;
use std::error::Error;
use std::io::Write;
use std::process::ExitCode;

/// Lets the editor recognise this program and attach a game to it.
static PROGRAM: Marker = Marker::new(Kind::Game, env!("CARGO_PKG_VERSION"));

/// `crates/modules/tests/licenses.rs` writes this file.
const LICENSES: &str = include_str!("../licenses.txt");

const HELP: &str = "\
isotope-game [options]

  --connect HOST[:PORT][#FINGERPRINT]
                         join a server instead of playing alone. The server shows
                         the fingerprint of its key when it starts. With it, you
                         can be sure to reach that server the first time too. If
                         you don't have its game, you can download it
  --find-servers         list the servers on this network
  --project FOLDER       play the game in this folder instead of the built-in one
  --map NAME             the map to play alone, such as maps/start.map in a project
                         (default: the one that opens first)
  --renderer NAME        use only this renderer (default: the one in machine.toml
                         if it works, or else the first that does)
  --record FOLDER        keep a file of each game that you play alone, from which it can
                         run again. It doesn't have your name
  --record-texts         record your name and what you write too
  --replay FILE          watch a game that was recorded, here or on a server. P
                         pauses, the left and right arrow change the speed, and the
                         key for cameras shows what each player sees
  --licenses             show the licenses of everything in this program

Click to look around, Esc to free the mouse. W A S D move, Space jumps,
Control ducks, Shift walks, E uses what you look at, V changes the camera. F3
shows frame times and the position, then also where the time goes, and then
nothing. The key left of 1 opens the console. F11 or Alt+Enter switches full screen; on macOS, it is
Control+Command+F.";

/// For an exported game, after its name. Its keys are its own business.
const EXPORTED_HELP: &str = "  --connect HOST[:PORT][#FINGERPRINT]
                         join a server instead of playing alone
  --find-servers         list the servers on this network
  --map NAME             the map to play alone (default: the one that opens first)
  --renderer NAME        use only this renderer (default: the first that works)
  --record FOLDER        keep a file of each game that you play alone, from which it can
                         run again. It doesn't have your name
  --record-texts         record your name and what you write too
  --replay FILE          watch a game that was recorded, here or on a server. P
                         pauses, the left and right arrow change the speed, and the
                         key for cameras shows what each player sees
  --licenses             show the licenses of everything in this program";

#[derive(Clone, Default)]
struct Arguments {
    connect: Option<String>,
    project: Option<String>,
    map: Option<String>,
    renderer: Option<String>,
    record: Option<String>,
    record_texts: bool,
    replay: Option<String>,
}

enum Asked {
    /// Only to print this.
    Text(String),
    FindServers,
    Play(Arguments),
}

fn arguments(
    mut args: impl Iterator<Item = String>,
    content: Option<&Content>,
) -> Result<Asked, String> {
    let help = || match content {
        Some(content) => {
            let (name, version) = (&*content.settings.name, &*content.settings.version);
            format!("{name} {version}\n\n{EXPORTED_HELP}")
        }
        None => HELP.into(),
    };
    let mut options = Arguments::default();
    while let Some(name) = args.next() {
        let place = match name.as_str() {
            "--connect" => &mut options.connect,
            "--project" if content.is_none() => &mut options.project,
            "--map" => &mut options.map,
            "--renderer" => &mut options.renderer,
            "--record" => &mut options.record,
            "--record-texts" => {
                options.record_texts = true;
                continue;
            }
            "--replay" => &mut options.replay,
            "--help" => return Ok(Asked::Text(help())),
            "--find-servers" => return Ok(Asked::FindServers),
            "--licenses" => {
                let credits = content.map(Content::credits).unwrap_or_default();
                return Ok(Asked::Text(format!("{LICENSES}{credits}")));
            }
            _ => return Err(format!("unknown option {name:?}\n\n{}", help())),
        };
        *place = Some(args.next().ok_or(format!("{name} needs a value"))?);
    }
    Ok(Asked::Play(options))
}

/// The game that is attached to this program, if any.
fn content(script_endings: &[&str]) -> Result<Option<Content>, Box<dyn Error>> {
    let attached = PROGRAM.attached();
    let attached = attached.map_err(|error| format!("this program {error}"))?;
    let open =
        |found: Attached| Content::open(found.file, found.start, found.length, script_endings);
    Ok(attached.map(open).transpose()?)
}

/// Adds the project, and the settings of the player and this computer.
fn options(
    arguments: Arguments,
    content: Option<Content>,
    script_endings: &[&str],
) -> Result<Options, Box<dyn Error>> {
    let names = modules::names(MODULES);
    let is_exported = content.is_some();
    let project = match (content, arguments.project) {
        (Some(content), _) => Some(content.project(&names)?),
        (None, Some(folder)) => Some(packages::open(folder.as_ref(), &names, script_endings)?),
        (None, None) => None,
    };
    let replay = arguments.replay.map(|path| recording(&path)).transpose()?;
    let options = Options::with_settings(Maps { project })?;
    Ok(Options {
        connect: arguments.connect,
        map: arguments.map,
        renderer: arguments.renderer,
        record: arguments.record.map(Into::into),
        record_texts: arguments.record_texts,
        replay,
        is_exported,
        ..options
    })
}

fn recording(path: &str) -> Result<Recording, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("{path:?}: {error}"))?;
    recordings::open(file).map_err(|error| format!("{path:?}: {error}"))
}

/// Lets the player play on servers whose game they don't have. `None` if there is no place
/// for downloads.
fn visits(arguments: Arguments, own: &Options) -> Option<Visits> {
    let project = own.maps.project.as_ref();
    let renderer = arguments.renderer.clone();
    Some(Visits {
        downloads: Downloads::usual()?,
        assemble: Box::new(|| Ok(modules::assemble(MODULES)?)),
        modules: modules::names(MODULES),
        home: Box::new(move || {
            let mut registry = modules::assemble(MODULES)?;
            let endings: Vec<_> = registry.slot::<Languages>().file_endings().collect();
            options(arguments.clone(), content(&endings)?, &endings)
        }),
        has_menu: project.is_some_and(|project| project.settings.start_menu.is_some()),
        renderer,
    })
}

fn icon(client: &Client, name: &str) -> Option<Icon> {
    let picture = client.assets().load::<Texture>(name);
    // The log says so already.
    if picture.problem().is_some() {
        return None;
    }
    let icon = programs::window_icon(&picture.get());
    let (size, rgba) = icon
        .inspect_err(|error| tracing::warn!(%error, "the window has no icon"))
        .ok()?;
    Some(Icon { size, rgba })
}

fn run(
    mut registry: Registry,
    mut options: Options,
    diagnostics: &diagnostics::Diagnostics,
) -> Result<(), Box<dyn Error>> {
    let platform: Box<dyn Platform> = registry.take()?;
    options.messages = Some(diagnostics.messages());
    let reports = diagnostics.clone();
    options.save_report = Some(Box::new(move |text| {
        reports.save_report("performance", "json", text)
    }));
    options.untold_crash = diagnostics.take_untold_crash().and_then(|report| {
        let (name, folder) = (report.file_name()?, diagnostics.folder().to_owned());
        Some(UntoldCrash {
            report: name.to_string_lossy().into_owned(),
            show_folder: Box::new(move || diagnostics::open_folder(&folder)),
        })
    });
    let facts = diagnostics.clone();
    let project = options.maps.project.as_ref();
    let icon_name = project.and_then(|project| project.settings.icon.clone());
    let mut shell = Shell::new(&mut registry, options, move |renderer| {
        let name = format!("{} ({})", renderer.backend, renderer.device);
        facts.set_fact("renderer", name);
    })?;
    let window = WindowOptions {
        title: shell.client().title().into(),
        width: 1280,
        height: 720,
        icon: icon_name.and_then(|name| icon(shell.client(), &name)),
    };
    platform.run(window, &mut shell)?;
    Ok(())
}

fn play(is_exported: &mut bool) -> Result<(), Box<dyn Error>> {
    let mut registry = modules::assemble(MODULES)?;
    let endings: Vec<_> = registry.slot::<Languages>().file_endings().collect();
    // Only a program that has content can fail here.
    *is_exported = true;
    let content = content(&endings)?;
    *is_exported = content.is_some();
    let arguments = match arguments(std::env::args().skip(1), content.as_ref())? {
        Asked::Text(text) => return Ok(writeln!(std::io::stdout(), "{text}")?),
        Asked::FindServers => {
            let found = game_start::find_servers(&mut registry)?;
            return Ok(writeln!(std::io::stdout(), "{found}")?);
        }
        Asked::Play(arguments) => arguments,
    };
    let diagnostics = diagnostics::init(diagnostics::Config {
        program: "isotope-game",
        version: env!("CARGO_PKG_VERSION"),
        user_folder: content
            .as_ref()
            .map_or_else(project::user_folder, Content::player_folder),
        console: "info",
    })?;
    let options = options(arguments.clone(), content, &endings).map(|options| Options {
        visits: visits(arguments, &options),
        ..options
    });
    options
        .and_then(|options| run(registry, options, &diagnostics))
        .inspect_err(|error| tracing::error!(%error, "stopped"))
}

/// An exported game has no console on Windows.
#[cfg(windows)]
fn show(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut (), text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    const ERROR: u32 = 0x10;
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let text = wide(&text.replace('\0', " "));
    let program = std::env::current_exe().unwrap_or_default();
    let name = program.file_stem().unwrap_or_default().to_string_lossy();
    // SAFETY: both texts end with a zero and outlive the call, and no owner is needed.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            wide(&name).as_ptr(),
            ERROR,
        )
    };
}

fn main() -> ExitCode {
    // This same program, started once more, reports crashes that it can't report itself.
    if let Some(code) = diagnostics::serve() {
        return code;
    }
    // Scripts of servers run in this same program, started once more.
    if let Some(code) = script_process::serve(MODULES) {
        return code;
    }
    let mut is_exported = false;
    match play(&mut is_exported) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let text = project::explain(&*error);
            eprintln!("{text}");
            #[cfg(windows)]
            if is_exported {
                show(&text);
            }
            ExitCode::FAILURE
        }
    }
}
