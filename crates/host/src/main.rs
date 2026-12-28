// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! `host [auto|gl|soft] [out.png]` draws the room and saves a screenshot.

use render_api::Target;
use std::{env, error::Error, fs::File, io::BufWriter};

fn main() -> Result<(), Box<dyn Error>> {
    let diagnostics = diagnostics::init(diagnostics::Config {
        program: "host",
        version: env!("CARGO_PKG_VERSION"),
        directory: "logs".into(),
    })?;
    let mut args = env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "auto".into());
    let path = args.next().unwrap_or_else(|| "room.png".into());

    let target = Target::Offscreen {
        width: 1280,
        height: 720,
    };
    let mut renderer = host::open((name != "auto").then_some(name.as_str()), target)?;
    let info = renderer.info();
    diagnostics.set_fact("renderer", format!("{} ({})", info.backend, info.device));
    tracing::info!(
        renderer = info.backend,
        device = info.device,
        "renderer ready"
    );
    let room = game_room::Room::load(renderer.as_mut())?;
    renderer.render(&room.frame())?;
    let image = renderer.capture()?;

    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(&path)?),
        image.width,
        image.height,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(&image.rgba)?;
    tracing::info!(path, "screenshot saved");
    Ok(())
}
