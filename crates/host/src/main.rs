// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! `host [auto|gl|soft] [out.png] [map] [x,y,z,yaw,pitch]` draws a map and saves
//! a screenshot. `map` is a file, or the name of a built-in map. The camera is
//! in metres and degrees, and starts at the eyes of the first spawn.

use game_client::scene::{Scene, camera};
use glam::Vec3;
use map_api::{Format, Map};
use render_api::{Camera, Frame, Renderers, Target};
use std::io::{self, BufWriter, Read};
use std::{env, error::Error, fs::File};

fn load_map(format: Format, name: &str) -> Result<Map, Box<dyn Error>> {
    let file = match content::map(name) {
        Some(file) => file.to_vec(),
        None => read_file(name).map_err(|e| format!("cannot read the map {name}: {e}"))?,
    };
    let map = (format.parse)(&file).map_err(|e| format!("{name}: {e}"))?;
    Ok(map)
}

/// Stops soon after the largest size a map may have, so that its reader refuses
/// a larger file before it fills the memory.
fn read_file(name: &str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let limit = map_api::MAX_FILE_BYTES as u64 + 1;
    File::open(name)?.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn view(map: &Map, wanted: Option<&str>) -> Result<Camera, Box<dyn Error>> {
    let Some(wanted) = wanted else {
        let spawn = map.spawns.first().ok_or("the map has no spawn")?;
        return Ok(camera(spawn.position + Vec3::Z * 1.6, spawn.yaw, 0.0));
    };
    let numbers: Vec<f32> = wanted
        .split(',')
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    let [x, y, z, yaw, pitch] = numbers[..] else {
        return Err("the camera needs five numbers: x,y,z,yaw,pitch".into());
    };
    Ok(camera(
        Vec3::new(x, y, z),
        yaw.to_radians(),
        pitch.to_radians(),
    ))
}

fn main() -> Result<(), Box<dyn Error>> {
    let diagnostics = diagnostics::init(diagnostics::Config {
        program: "host",
        version: env!("CARGO_PKG_VERSION"),
        directory: "logs".into(),
    })?;
    let mut registry = modules::assemble(host::MODULES)?;
    let mut args = env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "auto".into());
    let path = args.next().unwrap_or_else(|| "room.png".into());
    let map = load_map(
        registry.take()?,
        &args.next().unwrap_or_else(|| "room".into()),
    )?;
    let camera = view(&map, args.next().as_deref())?;

    let target = Target::Offscreen {
        width: 1280,
        height: 720,
    };
    let mut renderer = registry
        .take::<Renderers>()?
        .open((name != "auto").then_some(name.as_str()), target)?;
    let info = renderer.info();
    diagnostics.set_fact("renderer", format!("{} ({})", info.backend, info.device));
    tracing::info!(
        renderer = info.backend,
        device = info.device,
        "renderer ready"
    );
    let scene = Scene::load(renderer.as_mut(), &map)?;
    renderer.render(&Frame {
        camera,
        clear: [0.0; 3],
        draws: &scene.draws(&[]),
    })?;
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
