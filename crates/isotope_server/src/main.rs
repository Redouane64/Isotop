// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The dedicated server. It has no graphics, no sound and no window.

use content::Maps;
use modules::Module;
use net_api::{OnlineNetwork, SecureConnections};
use programs::{Kind, Marker};
use script_api::Languages;
use std::error::Error;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

/// What this program is made of.
const MODULES: &[&dyn Module] = &[
    &net_udp::UdpModule,
    &net_noise::NoiseModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    // Shots hit the model of the players, whose file has pictures in it.
    &texture_png::PngModule,
    &model_gltf::GltfModule,
    &mechanisms::MechanismsModule,
    &pushables::PushablesModule,
    #[cfg(feature = "luau")]
    &script_luau::LuauModule,
];

/// Lets the editor recognise this program and attach a game to it.
static PROGRAM: Marker = Marker::new(Kind::Server, env!("CARGO_PKG_VERSION"));

/// `crates/modules/tests/licenses.rs` writes this file.
const LICENSES: &str = include_str!("../licenses.txt");

const HELP: &str = "\
isotope-server [options]

  --listen ADDRESS:PORT  where to wait for players (default 0.0.0.0:27500)
  --project FOLDER       play the game in this folder instead of the built-in one
  --map NAME             the map to play, such as maps/start.map in a project
                         (default: the one that opens first)
  --players NUMBER       how many may join (default 16)
  --licenses             show the licenses of everything in this program

The server's key is in server.key, in the folder where it starts. Keep it
secret, and keep it when you move the server, or players are warned.";

struct Options {
    listen: SocketAddr,
    project: Option<PathBuf>,
    map: Option<String>,
    players: usize,
}

enum Asked {
    /// Only to print this.
    Text(&'static str),
    Serve(Options),
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Asked, String> {
    let mut options = Options {
        listen: ([0, 0, 0, 0], game_shared::DEFAULT_PORT).into(),
        project: None,
        map: None,
        players: 16,
    };
    while let Some(name) = args.next() {
        match name.as_str() {
            "--help" => return Ok(Asked::Text(HELP)),
            "--licenses" => return Ok(Asked::Text(LICENSES)),
            _ => {}
        }
        let mut value = || args.next().ok_or(format!("{name} needs a value"));
        let wrong = |v: &str| format!("{name} cannot be {v:?}");
        match name.as_str() {
            "--listen" => {
                let v = value()?;
                options.listen = v.parse().map_err(|_| wrong(&v))?;
            }
            "--project" => options.project = Some(value()?.into()),
            "--map" => options.map = Some(value()?),
            "--players" => {
                let v = value()?;
                options.players = v.parse().map_err(|_| wrong(&v))?;
            }
            _ => return Err(format!("unknown option {name:?}\n\n{HELP}")),
        }
    }
    Ok(Asked::Serve(options))
}

fn run(options: Options) -> Result<(), Box<dyn Error>> {
    let attached = PROGRAM.attached();
    if let Some(content) = attached.map_err(|error| format!("this program {error}"))? {
        tracing::info!(bytes = content.length, "a game is attached");
    }
    let mut registry = modules::assemble(MODULES)?;
    let physics: physics_api::Backend = registry.take()?;
    let map_format: map_api::Format = registry.take()?;
    let OnlineNetwork(network) = registry.take()?;
    let SecureConnections(secure) = registry.take()?;
    let names = modules::names(MODULES);
    let endings: Vec<_> = registry.slot::<Languages>().file_endings().collect();
    let maps = Maps {
        project: options
            .project
            .map(|folder| packages::open(&folder, &names, &endings))
            .transpose()?,
    };
    let map_name = options.map.unwrap_or_else(|| maps.start().into());
    let (map, map_checksum) = maps.load(map_format, physics, &map_name)?;
    let (entity_types, _) = maps.entity_types(&mut registry);
    let assets = maps.assets(registry.take()?);
    let transport = network
        .open(options.listen)
        .map_err(|e| format!("cannot listen on {}: {e}", options.listen))?;
    // Beside the logs, and not in the project, which people share.
    let (transport, fingerprint) = secure.host(transport, Path::new("."))?;
    tracing::info!(fingerprint, "players can add # and this to the address");
    tracing::info!(port = transport.address()?.port(), "listening");
    let config = game_server::Config {
        map: &map,
        map_name,
        map_checksum,
        max_players: options.players,
        entity_types,
    };
    let mut server = game_server::Server::new(transport, physics, config)?;
    server.set_player_body(hitboxes::Body::load(&assets));
    server.set_weapons(maps.weapons().0);
    let start = Instant::now();
    let mut has_warned = false;
    loop {
        let wait = server.update(start.elapsed());
        let asks = server.take_asks();
        if !asks.is_empty() && !std::mem::replace(&mut has_warned, true) {
            tracing::warn!(
                "this server can't save or load games or change the map, as a script wants"
            );
        }
        std::thread::sleep(wait);
    }
}

fn start() -> Result<(), Box<dyn Error>> {
    let options = match options(std::env::args().skip(1))? {
        Asked::Text(text) => return Ok(writeln!(std::io::stdout(), "{text}")?),
        Asked::Serve(options) => options,
    };
    diagnostics::init(diagnostics::Config {
        program: "isotope-server",
        version: env!("CARGO_PKG_VERSION"),
        directory: "logs".into(),
        console: "info",
    })?;
    run(options).inspect_err(|error| tracing::error!(%error, "stopped"))
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
