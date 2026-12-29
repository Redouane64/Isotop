// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saves the pictures in `docs/screenshots` that `isotope-editor screenshot`
//! can't take, because they need the real game: `loading.png`, and
//! `multiplayer.png`, where six players are on one server.
//!
//!     cargo run -p isotope_game --example screenshots -- examples/showcase FOLDER

use assets::Assets;
use content::Maps;
use game_client::session::Session;
use game_client::{Client, Config, LoadMap};
use game_shared::TICKS_PER_SECOND;
use isotope_game::{MODULES, load_map, local_server};
use net_memory::Network;
use physics_api::Command;
use platform_api::{App, Window};
use render_api::{Image, Renderers, Target};
use std::error::Error;
use std::fs::File;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// What the other players do before the picture: seconds they walk, and in which
/// direction, in degrees.
const OTHERS: [(f32, f32); 5] = [
    (0.3, -40.0),
    (0.25, 160.0),
    (0.0, 185.0),
    (0.45, 10.0),
    (0.0, 160.0),
];

/// Remembers its title.
#[derive(Default)]
struct NoWindow(String);

impl Window for NoWindow {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 1280,
            height: 720,
        }
    }
    fn scale(&self) -> f32 {
        2.0
    }
    fn set_title(&mut self, title: &str) {
        self.0 = title.into();
    }
    fn capture_mouse(&mut self, _: bool) {}
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let mut folder = || arguments.next().ok_or("name a project and a folder");
    let project = project::open(folder()?.as_ref(), &modules::names(MODULES))?;
    let folder = folder()?;
    let folder = Path::new(&folder);

    let mut registry = modules::assemble(MODULES)?;
    let (format, physics) = (registry.take()?, registry.take()?);
    let renderers: Renderers = registry.take()?;
    let network = Network::default();
    // Without a cache, so that there is something to wait for.
    let assets = Assets::new(vec![Box::new(project.files()?)], registry.take()?, None);
    let maps = Rc::new(Maps {
        project: Some(project),
    });
    let load = || -> LoadMap { load_map(format, physics, maps.clone()) };
    let (name, types) = (maps.start(), registry.take()?);
    let map = load()(name)?;
    let players = OTHERS.len() + 1;
    let (mut server, address) = local_server(&network, physics, types, name, map, players)?;
    let mut client = Client::new(Config {
        transport: Box::new(network.endpoint()),
        server: address,
        physics,
        load_map: load(),
        assets,
        open_renderer: Box::new(move |target| renderers.open(None, target)),
        audio: Box::new(audio_silent::Silent::default()),
        companion: None,
        mouse_sensitivity: 3.0,
    })?;
    let mut others = Vec::new();
    let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
    let mut now = Duration::ZERO;
    let mut window = NoWindow::default();
    client.start(&mut window)?;

    let mut is_loading_saved = false;
    let mut played = 0.0;
    while played < 2.0 {
        // Loading takes no time in the game, so that the pictures are the same
        // on every computer.
        if !client.is_loading() {
            now += tick;
            server.update(now);
        }
        client.frame(&mut window, now)?;
        // The others join one after the other, for the order of the spawns.
        if !client.is_loading()
            && client.session().player().is_some()
            && others.len() < OTHERS.len()
        {
            let transport = Box::new(network.endpoint());
            let mut other = Session::new(transport, address, physics, load())?;
            while other.player().is_none() {
                now += tick;
                server.update(now);
                other.update(now, Command::default())?;
            }
            others.push(other);
        }
        for (other, (seconds, facing)) in others.iter_mut().zip(OTHERS) {
            let command = Command {
                forward: if played < seconds { 127 } else { 0 },
                yaw: facing.to_radians(),
                ..Default::default()
            };
            other.update(now, command)?;
        }
        if client.is_loading() {
            let percent = window.0.strip_prefix("Isotope - loading ");
            let percent = percent.and_then(|text| text.strip_suffix('%')?.parse().ok());
            if !is_loading_saved && percent.is_some_and(|percent: u32| percent >= 50) {
                save(&folder.join("loading.png"), &capture(&mut client)?)?;
                is_loading_saved = true;
            }
        } else if others.len() == OTHERS.len() {
            played += tick.as_secs_f32();
        }
    }
    save(&folder.join("multiplayer.png"), &capture(&mut client)?)?;
    let missed = "the map was ready before a picture of loading it could be taken";
    is_loading_saved.then_some(()).ok_or(missed.into())
}

fn capture(client: &mut Client) -> Result<Image, Box<dyn Error>> {
    Ok(client.capture().ok_or("nothing was drawn")??)
}

/// Never replaces a file.
fn save(path: &Path, image: &Image) -> Result<(), Box<dyn Error>> {
    let mut encoder = png::Encoder::new(File::create_new(path)?, image.width, image.height);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header()?;
    let rgb: Vec<u8> = (image.rgba.as_chunks::<4>().0.iter())
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect();
    writer.write_image_data(&rgb)?;
    Ok(writer.finish()?)
}
