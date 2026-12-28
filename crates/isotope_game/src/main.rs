// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The game. Alone, it runs its own server inside; with `--connect` it joins one.

use game_client::{Client, Companion, Config};
use isotope_game::{load_map, local_server};
use net_memory::Network;
use net_udp::Udp;
use platform_api::{Platform, WindowOptions};
use std::error::Error;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

const HELP: &str = "\
isotope-game [options]

  --connect HOST[:PORT]  join a server instead of playing alone
  --map NAME             the map to play alone (default room)
  --renderer NAME        use only this renderer (default: the first that works)

Click to look around, Esc to free the mouse. W A S D move, Space jumps,
Control ducks, Shift walks.";

#[derive(Default)]
struct Options {
    connect: Option<String>,
    map: Option<String>,
    renderer: Option<String>,
}

/// `None` when only help was asked for.
fn options(mut args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    let mut options = Options::default();
    while let Some(name) = args.next() {
        let place = match name.as_str() {
            "--connect" => &mut options.connect,
            "--map" => &mut options.map,
            "--renderer" => &mut options.renderer,
            "--help" => return Ok(None),
            _ => return Err(format!("unknown option {name:?}\n\n{HELP}")),
        };
        *place = Some(args.next().ok_or(format!("{name} needs a value"))?);
    }
    Ok(Some(options))
}

/// Accepts `name`, `name:port`, `1.2.3.4:port`, `::1` and `[::1]:port`.
fn resolve(host: &str) -> Result<SocketAddr, Box<dyn Error>> {
    let found = match host.to_socket_addrs() {
        Ok(found) => Ok(found),
        Err(_) => (host, game_shared::DEFAULT_PORT).to_socket_addrs(),
    };
    let first = found.ok().and_then(|mut addresses| addresses.next());
    first.ok_or_else(|| format!("cannot find the server {host:?}").into())
}

fn run(options: Options, diagnostics: &diagnostics::Diagnostics) -> Result<(), Box<dyn Error>> {
    let transport: Box<dyn net_api::Transport>;
    let server: SocketAddr;
    let mut companion: Option<Companion> = None;
    if let Some(host) = &options.connect {
        server = resolve(host)?;
        let any = match server {
            SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
            SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
        };
        transport = Box::new(Udp::bind(SocketAddr::new(any, 0))?);
    } else {
        let network = Network::default();
        let map = options.map.as_deref().unwrap_or("room");
        let (mut local, address) = local_server(&network, map, 1)?;
        server = address;
        transport = Box::new(network.endpoint());
        companion = Some(Box::new(move |now| {
            local.update(now);
        }));
    }

    let wanted = options.renderer;
    let facts = diagnostics.clone();
    let mut client = Client::new(Config {
        transport,
        server,
        physics: physics_classic::BACKEND,
        load_map: load_map(),
        open_renderer: Box::new(move |target| {
            let renderer = host::open(wanted.as_deref(), target)?;
            let info = renderer.info();
            facts.set_fact("renderer", format!("{} ({})", info.backend, info.device));
            Ok(renderer)
        }),
        companion,
    })?;
    let window = WindowOptions {
        title: "Isotope".into(),
        width: 1280,
        height: 720,
    };
    Box::new(platform_winit::Winit).run(window, &mut client)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let Some(options) = options(std::env::args().skip(1))? else {
        println!("{HELP}");
        return Ok(());
    };
    let diagnostics = diagnostics::init(diagnostics::Config {
        program: "isotope-game",
        version: env!("CARGO_PKG_VERSION"),
        directory: "logs".into(),
    })?;
    run(options, &diagnostics).inspect_err(|error| tracing::error!(%error, "stopped"))
}
