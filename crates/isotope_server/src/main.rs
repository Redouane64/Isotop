// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The dedicated server. It has no graphics, no sound and no window.

use content::Maps;
use modules::Module;
use net_api::OnlineNetwork;
use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

/// What this program is made of.
const MODULES: &[&dyn Module] = &[
    &net_udp::UdpModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &mechanisms::MechanismsModule,
    #[cfg(feature = "luau")]
    &script_luau::LuauModule,
];

const HELP: &str = "\
isotope-server [options]

  --listen ADDRESS:PORT  where to wait for players (default 0.0.0.0:27500)
  --project FOLDER       play the game in this folder instead of the built-in one
  --map NAME             the map to play, such as maps/start.map in a project
                         (default: the one that opens first)
  --players NUMBER       how many may join (default 16)";

struct Options {
    listen: SocketAddr,
    project: Option<PathBuf>,
    map: Option<String>,
    players: usize,
}

/// `None` when only help was asked for.
fn options(mut args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    let mut options = Options {
        listen: ([0, 0, 0, 0], game_shared::DEFAULT_PORT).into(),
        project: None,
        map: None,
        players: 16,
    };
    while let Some(name) = args.next() {
        if name == "--help" {
            return Ok(None);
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
    Ok(Some(options))
}

fn run(options: Options) -> Result<(), Box<dyn Error>> {
    let mut registry = modules::assemble(MODULES)?;
    let physics: physics_api::Backend = registry.take()?;
    let map_format: map_api::Format = registry.take()?;
    let OnlineNetwork(network) = registry.take()?;
    // A game may have no entity types.
    let entity_types: world::EntityTypes = registry.take().unwrap_or_default();
    let names = modules::names(MODULES);
    let maps = Maps {
        project: options
            .project
            .map(|folder| project::open(&folder, &names))
            .transpose()?,
    };
    let map_name = options.map.unwrap_or_else(|| maps.start().into());
    let (map, map_checksum) = maps.load(map_format, physics, &map_name)?;
    let transport = network
        .open(options.listen)
        .map_err(|e| format!("cannot listen on {}: {e}", options.listen))?;
    tracing::info!(port = transport.address()?.port(), "listening");
    let config = game_server::Config {
        map: &map,
        map_name,
        map_checksum,
        max_players: options.players,
        entity_types,
    };
    let mut server = game_server::Server::new(transport, physics, config)?;
    let start = Instant::now();
    loop {
        let wait = server.update(start.elapsed());
        std::thread::sleep(wait);
    }
}

fn start() -> Result<(), Box<dyn Error>> {
    let Some(options) = options(std::env::args().skip(1))? else {
        println!("{HELP}");
        return Ok(());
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
