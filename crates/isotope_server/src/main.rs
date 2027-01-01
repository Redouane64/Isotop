// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The dedicated server. It has no graphics, no sound and no window.

mod remote;

use assets::Assets;
use camera_api::Cameras;
use content::{Maps, ScriptWatch};
use game_server::Download;
use game_shared::protocol::Offer;
use map_api::Map;
use map_visibility::Visibility;
use modules::{Module, Registry};
use net_api::{OnlineNetwork, SecureConnections};
use packages::Content;
use programs::{Attached, Kind, Marker};
use script_api::Languages;
use std::error::Error;
use std::io::{self, ErrorKind, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

/// What this program is made of.
const MODULES: &[&dyn Module] = &[
    &net_udp::UdpModule,
    &net_noise::NoiseModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    // They say which walls hide players.
    &material_toml::MaterialModule,
    // Lines from scripts hit the model of the players, whose file has pictures in it.
    &texture_png::PngModule,
    &model_gltf::GltfModule,
    &mechanisms::MechanismsModule,
    &pushables::PushablesModule,
    // Only to know how far they are from the players.
    &cameras::CamerasModule,
    #[cfg(feature = "luau")]
    &script_luau::LuauModule,
];

/// Lets the editor recognise this program and attach a game to it.
static PROGRAM: Marker = Marker::new(Kind::Server, env!("CARGO_PKG_VERSION"));

/// `crates/modules/tests/licenses.rs` writes this file.
const LICENSES: &str = include_str!("../licenses.txt");

const HELP: &str = "\
isotope-server [options]
isotope-server --administer HOST[:PORT][#FINGERPRINT] [--password-file FILE] [COMMAND...]
                         send this command to a server that runs elsewhere, or all lines of
                         the standard input. The password is the first line of the file. The
                         server logs the fingerprint of its key when it starts

  --listen ADDRESS:PORT  where to wait for players (default 0.0.0.0:27500)
  --project FOLDER       play the game in this folder instead of the built-in one
  --map NAME             the map to play, such as maps/start.map in a project
                         (default: the one that opens first)
  --players NUMBER       how many may join (default 16)
  --key-folder FOLDER    where the server's key is, in server.key (default: your own
                         folder for Isotope)
  --cheats               let players cheat, such as going anywhere at once
  --downloads NUMBER     how many kB per second the server sends at most to players who
                         don't have the project and download it (default 1000). They
                         get all maps and everything else in it but the folders scripts
                         and groups. 0 offers nothing
  --licenses             show the licenses of everything in this program

Keep the server's key secret, and take it along when you move the server, or
players are warned.";

/// For an exported server, after its name.
const EXPORTED_HELP: &str =
    "  --administer HOST[:PORT][#FINGERPRINT] [--password-file FILE] [COMMAND...]
                         send this command to a server that runs elsewhere, or all lines of
                         the standard input. The password is the first line of the file. The
                         server logs the fingerprint of its key when it starts
  --listen ADDRESS:PORT  where to wait for players (default 0.0.0.0:27500)
  --map NAME             the map to play (default: the one that opens first)
  --players NUMBER       how many may join (default 16)
  --key-folder FOLDER    where the server's key is, in server.key (default: your own
                         folder for this game)
  --cheats               let players cheat, such as going anywhere at once
  --licenses             show the licenses of everything in this program

Keep the server's key secret, and take it along when you move the server, or
players are warned.";

struct Options {
    listen: SocketAddr,
    project: Option<PathBuf>,
    map: Option<String>,
    players: usize,
    key_folder: Option<PathBuf>,
    cheats: bool,
    /// In kB per second.
    downloads: u32,
}

enum Asked {
    /// Only to print this.
    Text(String),
    Serve(Options),
}

fn options(
    mut args: impl Iterator<Item = String>,
    content: Option<&Content>,
) -> Result<Asked, String> {
    let help = || match content {
        Some(content) => {
            let (name, version) = (&*content.settings.name, &*content.settings.version);
            format!("Server of {name} {version}\n\n{EXPORTED_HELP}")
        }
        None => HELP.into(),
    };
    let mut options = Options {
        listen: ([0, 0, 0, 0], game_shared::DEFAULT_PORT).into(),
        project: None,
        map: None,
        players: 16,
        key_folder: None,
        cheats: false,
        downloads: 1000,
    };
    while let Some(name) = args.next() {
        match name.as_str() {
            "--help" => return Ok(Asked::Text(help())),
            "--licenses" => {
                let credits = content.map(Content::credits).unwrap_or_default();
                return Ok(Asked::Text(format!("{LICENSES}{credits}")));
            }
            "--cheats" => {
                options.cheats = true;
                continue;
            }
            _ => {}
        }
        let mut value = || args.next().ok_or(format!("{name} needs a value"));
        let wrong = |v: &str, needed| format!("{name} needs {needed}, not {v:?}");
        match name.as_str() {
            "--listen" => {
                let v = value()?;
                let needed = "an address and a port, such as 0.0.0.0:27500";
                options.listen = v.parse().map_err(|_| wrong(&v, needed))?;
            }
            "--project" if content.is_none() => options.project = Some(value()?.into()),
            "--map" => options.map = Some(value()?),
            "--key-folder" => options.key_folder = Some(value()?.into()),
            "--downloads" if content.is_none() => {
                let v = value()?;
                options.downloads = v.parse().map_err(|_| wrong(&v, "a whole number"))?;
            }
            "--players" => {
                let v = value()?;
                options.players = v.parse().map_err(|_| wrong(&v, "a whole number"))?;
            }
            _ => return Err(format!("unknown option {name:?}\n\n{}", help())),
        }
    }
    Ok(Asked::Serve(options))
}

/// The game that is attached to this program, if any.
fn content(script_endings: &[&str]) -> Result<Option<Content>, Box<dyn Error>> {
    let attached = PROGRAM.attached();
    let attached = attached.map_err(|error| format!("this program {error}"))?;
    let open =
        |found: Attached| Content::open(found.file, found.start, found.length, script_endings);
    Ok(attached.map(open).transpose()?)
}

fn no_listening(address: SocketAddr, error: &io::Error) -> String {
    let why = match error.kind() {
        ErrorKind::AddrInUse => {
            "another program already uses this port, perhaps another server. Stop it, or choose \
             another port with --listen"
        }
        ErrorKind::AddrNotAvailable => {
            "this is not an address of this computer. 0.0.0.0 stands for all that it has"
        }
        ErrorKind::PermissionDenied => {
            "the system does not allow it. Choose a port above 1023 with --listen"
        }
        _ => return format!("cannot listen on {address}: {error}"),
    };
    format!("cannot listen on {address}: {why}")
}

/// Where the server's key is, if nobody chose a folder. Never the current one, because that
/// can be a project from a stranger who knows the key in it.
fn default_key_folder(content: Option<&Content>) -> Result<PathBuf, &'static str> {
    let folder = user_folder(content).ok_or(
        "the system names no folder for your files, so the server has no place for its key. \
         Choose one with --key-folder",
    )?;
    if Path::new("server.key").exists() {
        tracing::warn!(
            "the server.key in the current folder is not used. If it is yours, start with \
             --key-folder ."
        );
    }
    Ok(folder)
}

/// Where the files of whoever runs the server belong.
fn user_folder(content: Option<&Content>) -> Option<PathBuf> {
    content.map_or_else(project::user_folder, Content::player_folder)
}

/// How far the camera of a player can be from their eyes, in metres.
fn camera_reach(cameras: &Cameras, maps: &Maps) -> f32 {
    let allowed = match &maps.project {
        Some(project) => project.cameras(&cameras.names()),
        None => Ok(None),
    };
    let allowed = allowed.map_err(|error| error.to_string());
    match allowed.and_then(|names| cameras.allowed(names)) {
        Ok(cameras) => cameras.reach(),
        Err(error) => {
            // The games of the players may have it.
            tracing::warn!(error, "cheaters can see players through walls");
            f32::INFINITY
        }
    }
}

/// The project for players who don't have it. Without it, they can't join, but everyone
/// else can.
fn download(folder: &Path, script_endings: &[&str]) -> Option<Download> {
    let start = Instant::now();
    let built = packages::build_download(folder, script_endings);
    let warn = |error: &project::Error| {
        let error = project::explain(error);
        tracing::warn!(error, "players can't download the project from this server");
    };
    let built = built.inspect_err(warn).ok()?;
    let about = built.description;
    let offer = Offer {
        sha256: built.sha256,
        size: built.bytes.len() as u64,
        name: about.name.to_string(),
        version: about.version.to_string(),
        author: about.author.to_string(),
        license: about.license.to_string(),
    };
    tracing::info!(
        bytes = offer.size,
        took = ?start.elapsed(),
        "anyone can download the project, without its scripts; --downloads 0 stops that"
    );
    let bytes = built.bytes.into();
    Some(Download { offer, bytes })
}

/// What can be seen from where. This takes some seconds at most.
fn find_visibility(map: &Map, assets: &Assets) -> Visibility {
    let start = Instant::now();
    let materials = map.textures.iter();
    let materials = materials.map(|name| content::material(assets, name));
    // With a broken file, nobody knows. Then it must not hide anyone.
    let see_through = materials.map(|m| m.problem().is_some() || m.get().is_see_through());
    let see_through: Vec<bool> = see_through.collect();
    let visibility = Visibility::new(map, &see_through);
    tracing::info!(took = ?start.elapsed(), "ready to hide players behind walls");
    visibility
}

fn run(
    mut registry: Registry,
    options: Options,
    content: Option<Content>,
    script_endings: &[&str],
) -> Result<(), Box<dyn Error>> {
    let key_folder = match options.key_folder {
        Some(folder) => folder,
        None => default_key_folder(content.as_ref())?,
    };
    let names = modules::names(MODULES);
    let folder = options.project.clone().filter(|_| options.downloads > 0);
    let is_exported = content.is_some();
    let project = match (content, options.project) {
        (Some(content), _) => Some(content.project(&names)?),
        (None, Some(folder)) => Some(packages::open(&folder, &names, script_endings)?),
        (None, None) => None,
    };
    let offered = folder.and_then(|folder| download(&folder, script_endings));
    let maps = Maps { project };
    maps.unread_folder();
    let physics: physics_api::Backend = registry.take()?;
    let map_format: map_api::Format = registry.take()?;
    let OnlineNetwork(network) = registry.take()?;
    let SecureConnections(secure) = registry.take()?;
    let map_name = options.map.unwrap_or_else(|| maps.start().into());
    let (_, controls, _) = controls::load(maps.project.as_ref(), Some(&map_name));
    let actions: Vec<_> = controls.own().map(|name| name.to_string()).collect();
    let reach = camera_reach(&registry.take().unwrap_or_default(), &maps);
    let watch = maps.project.as_ref().filter(|_| !is_exported);
    let watch = watch.map(ScriptWatch::start).transpose()?;
    let (item_scripts, _) = maps.item_scripts(registry.slot(), &actions);
    let mut assets = maps.assets(registry.take()?);
    let loaded = maps.load(map_format, physics, &assets, &map_name)?;
    let types = registry.take().unwrap_or_default();
    let languages = registry.take().unwrap_or_default();
    let (entity_types, mut scripts) = maps.with_live_scripts(types, languages, watch);
    if maps.project.is_some() {
        assets.watch()?;
    }
    let visibility = reach
        .is_finite()
        .then(|| find_visibility(&loaded.map, &assets));
    let is_stopped = Arc::new(AtomicBool::new(false));
    let stop = is_stopped.clone();
    // Ctrl+C, and what systems send to end a program.
    ctrlc::set_handler(move || stop.store(true, Relaxed))?;
    let transport = network
        .open(options.listen)
        .map_err(|error| no_listening(options.listen, &error))?;
    let (transport, fingerprint) = secure.host(transport, &key_folder)?;
    tracing::info!(fingerprint, "players can add # and this to the address");
    tracing::info!(port = transport.address()?.port(), "listening");
    let config = game_server::Config {
        map: &loaded.map,
        map_name,
        map_checksum: loaded.checksum,
        max_players: options.players,
        entity_types,
    };
    let mut server = game_server::Server::new(transport, physics, config)?;
    if let Some(visibility) = visibility {
        server.hide_unseen(visibility, reach);
    }
    server.follow_player(hitboxes::Player::follow(&assets));
    if let Some(download) = offered {
        server.offer(download, options.downloads.saturating_mul(1000));
    }
    server.set_item_scripts(item_scripts);
    server.set_actions(actions);
    if options.cheats {
        tracing::warn!("players can cheat on this server");
        server.allow_cheats(true);
    }
    let start = Instant::now();
    let mut has_warned = false;
    while !is_stopped.load(Relaxed) {
        if let Some(scripts) = &mut scripts
            && let Some(changed) = scripts.changed()
        {
            server.change_entity_types(changed.types);
            scripts.log_mistakes(server.reload_item_scripts(changed.items));
        }
        let wait = server.update(start.elapsed());
        let asks = server.take_asks();
        if !asks.is_empty() && !std::mem::replace(&mut has_warned, true) {
            tracing::warn!(
                "this server can't save or load games or change the map, as a script wants"
            );
        }
        std::thread::sleep(wait);
    }
    server.close();
    tracing::info!("stopped");
    Ok(())
}

fn start() -> Result<(), Box<dyn Error>> {
    let mut registry = modules::assemble(MODULES)?;
    let endings: Vec<_> = registry.slot::<Languages>().file_endings().collect();
    let content = content(&endings)?;
    let mut args = std::env::args().skip(1).peekable();
    if args.next_if_eq("--administer").is_some() {
        return remote::run(args, registry, user_folder(content.as_ref()));
    }
    let options = match options(std::env::args().skip(1), content.as_ref())? {
        Asked::Text(text) => return Ok(writeln!(std::io::stdout(), "{text}")?),
        Asked::Serve(options) => options,
    };
    diagnostics::init(diagnostics::Config {
        program: "isotope-server",
        version: env!("CARGO_PKG_VERSION"),
        user_folder: user_folder(content.as_ref()),
        console: "info",
    })?;
    let result = run(registry, options, content, &endings);
    result.inspect_err(|error| tracing::error!(%error, "stopped"))
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", project::explain(&*error));
            ExitCode::FAILURE
        }
    }
}
