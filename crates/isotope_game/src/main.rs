// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The game. Alone, it runs its own server inside; with `--connect` it joins one.

use isotope_game::{MODULES, Options, start};
use platform_api::{Platform, WindowOptions};
use std::error::Error;

const HELP: &str = "\
isotope-game [options]

  --connect HOST[:PORT]  join a server instead of playing alone
  --map NAME             the map to play alone (default room)
  --renderer NAME        use only this renderer (default: the first that works)

Click to look around, Esc to free the mouse. W A S D move, Space jumps,
Control ducks, Shift walks.";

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

fn run(options: Options, diagnostics: &diagnostics::Diagnostics) -> Result<(), Box<dyn Error>> {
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
