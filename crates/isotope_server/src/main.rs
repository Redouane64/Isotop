// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The dedicated server. It has no graphics, no sound and no window.

use modules::Module;
use net_api::OnlineNetwork;
use std::error::Error;
use std::net::SocketAddr;
use std::time::Instant;

/// What this program is made of.
const MODULES: &[&dyn Module] = &[
    &net_udp::UdpModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
];

const HELP: &str = "\
isotope-server [options]

  --listen ADDRESS:PORT  where to wait for players (default 0.0.0.0:27500)
  --map NAME             the map to play (default room)
  --players NUMBER       how many may join (default 16)";

struct Options {
    listen: SocketAddr,
    map: String,
    players: usize,
}

/// `None` when only help was asked for.
fn options(mut args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    let mut options = Options {
        listen: ([0, 0, 0, 0], game_shared::DEFAULT_PORT).into(),
        map: "room".into(),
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
            "--map" => options.map = value()?,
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
    let file = content::map(&options.map).ok_or_else(|| {
        let known: Vec<_> = content::map_names().collect();
        format!("no map {:?}; there is {}", options.map, known.join(", "))
    })?;
    let map = (map_format.parse)(file)?;
    let transport = network
        .open(options.listen)
        .map_err(|e| format!("cannot listen on {}: {e}", options.listen))?;
    tracing::info!(port = transport.address()?.port(), "listening");
    let config = game_server::Config {
        map: &map,
        map_name: options.map,
        map_checksum: game_shared::checksum(file),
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

fn main() -> Result<(), Box<dyn Error>> {
    let Some(options) = options(std::env::args().skip(1))? else {
        println!("{HELP}");
        return Ok(());
    };
    diagnostics::init(diagnostics::Config {
        program: "isotope-server",
        version: env!("CARGO_PKG_VERSION"),
        directory: "logs".into(),
    })?;
    run(options).inspect_err(|error| tracing::error!(%error, "stopped"))
}
