// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The dedicated server. It has no graphics, no sound and no window.

mod bans;
mod desk;
mod host;
mod options;
mod remote;
mod stage;
mod terminal;

use bans::Bans;
use camera_api::Cameras;
use content::Maps;
use desk::Desk;
use game_server::Download;
use game_shared::protocol::Offer;
use host::{Host, Origin};
use modules::{Module, Registry};
use net_api::{OnlineNetwork, SecureConnections};
use options::{Asked, Options, options};
use packages::Content;
use programs::{Attached, Kind, Marker};
use script_api::Languages;
use stage::Stage;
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
    &rigid_small::SmallModule,
    &map_text::TextModule,
    // They say which walls hide players.
    &material_toml::MaterialModule,
    // Lines from scripts hit the model of the players, whose file has pictures in it.
    &texture_jpeg::JpegModule,
    &texture_png::PngModule,
    &model_gltf::GltfModule,
    &mechanisms::MechanismsModule,
    &body_poses::BodyPosesModule,
    &pushables::PushablesModule,
    // Only to know how far they are from the players.
    &cameras::CamerasModule,
    #[cfg(feature = "luau")]
    &script_luau::LuauModule,
];

/// From the terminal, in one update.
const MAX_LINES: usize = 16;

/// Lets the editor recognise this program and attach a game to it.
static PROGRAM: Marker = Marker::new(Kind::Server, env!("CARGO_PKG_VERSION"));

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

/// A map that is missing must not end the server hours later.
fn find_all(maps: &Maps, names: &[String]) -> Result<(), project::Error> {
    names.iter().try_for_each(|name| maps.read(name).map(drop))
}

fn reply(desk: &mut Desk, to: Origin, answer: &str) {
    match to {
        Origin::Terminal => terminal::say(answer),
        Origin::Order(id) => desk.host().server.answer_order(id, answer),
    }
}

fn run(
    mut registry: Registry,
    options: Options,
    content: Option<Content>,
    script_endings: &[&str],
) -> Result<(), Box<dyn Error>> {
    options.warn_about_readers();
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
    let OnlineNetwork(network) = registry.take()?;
    let SecureConnections(secure) = registry.take()?;
    find_all(&maps, &options.maps)?;
    let first = options.map.or_else(|| options.maps.first().cloned());
    let first = first.unwrap_or_else(|| maps.start().into());
    let mut assets = maps.assets(registry.take()?);
    let is_project = maps.project.is_some();
    if is_project {
        assets.watch()?;
    }
    let stage = Stage {
        reach: camera_reach(&registry.take().unwrap_or_default(), &maps),
        physics: registry.take()?,
        rigid: registry.take().ok(),
        format: registry.take()?,
        players: options.players,
        recording: options.recording,
        is_live: is_project && !is_exported,
        maps,
        assets,
    };
    if stage
        .recording
        .as_ref()
        .is_some_and(|recording| recording.has_texts)
    {
        tracing::warn!("the names of players and what they write are recorded, so tell them");
    }
    let scene = stage.finish(stage.load(&first)?)?;
    let is_stopped = Arc::new(AtomicBool::new(false));
    let stop = is_stopped.clone();
    // Ctrl+C, and what systems send to end a program.
    terminal::on_stop(move || stop.store(true, Relaxed))?;
    let transport = network
        .open(options.listen)
        .map_err(|error| no_listening(options.listen, &error))?;
    let (transport, fingerprint) = secure.host(transport, &key_folder)?;
    let bans = Bans::open(&key_folder)?;
    tracing::info!(fingerprint, "players can add # and this to the address");
    tracing::info!(port = transport.address()?.port(), "listening");
    let (mut server, scripts) = stage.open(scene, transport)?;
    if let Some(download) = offered {
        server.offer(download, options.downloads.saturating_mul(1000));
    }
    if options.cheats {
        tracing::warn!("players can cheat on this server");
        server.allow_cheats(true);
    }
    for (name, value) in options.rules {
        server.set_rule(&name, Some(value))?;
    }
    server.set_name(options.name.clone())?;
    let password = server.set_password(options.password.as_deref());
    password.map_err(|error| format!("this can't be the password of players: {error}"))?;
    server.set_places_per_address(options.players_per_address);
    // The transport is a secure one.
    server.set_administration_password(options.administration_password.as_deref());
    server.set_bans(bans.list()).map_err(bans::error)?;
    if options.is_visible {
        server.introduce(Some(stage.maps.title().into()));
    }
    let mut desk = Desk::new(Host::new(
        options.name,
        options.maps,
        stage,
        (server, scripts),
        bans,
    ))?;
    let lines = terminal::listen();
    while !is_stopped.load(Relaxed) && !desk.host().has_stopped() {
        let wait = desk.host().update();
        for change in desk.host().take_changes() {
            let answer = desk.tell(&change);
            reply(&mut desk, change.origin, &answer);
        }
        let orders = desk.host().server.take_orders().into_iter();
        let orders = orders.map(|order| (Origin::Order(order.id), order.text));
        let typed = lines.try_iter().take(MAX_LINES);
        for (origin, text) in orders.collect::<Vec<_>>() {
            if let Some(answer) = desk.obey(&text, origin) {
                reply(&mut desk, origin, &answer);
            }
        }
        for line in typed {
            let answer = match line {
                Ok(line) => desk.obey(&line, Origin::Terminal),
                Err(why) => Some(why.into()),
            };
            if let Some(answer) = answer {
                reply(&mut desk, Origin::Terminal, &answer);
            }
        }
        std::thread::sleep(wait);
    }
    desk.host().server.close();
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
    let result = run(registry, *options, content, &endings);
    result.inspect_err(|error| tracing::error!(%error, "stopped"))
}

fn main() -> ExitCode {
    // This same program, started once more, reports crashes that it can't report itself.
    if let Some(code) = diagnostics::serve() {
        return code;
    }
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", project::explain(&*error));
            ExitCode::FAILURE
        }
    }
}
