// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that compile, play and show a map.

use assets::Assets;
use commands::{Command, Context, Error, Pictures, Problem};
use content::Maps;
use game_client::loading::{Contents, TOO_MANY_TEXTURES};
use game_client::scene::{Scene, Statistics, camera};
use game_client::session::Session;
use game_client::view::View;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use map_api::Map;
use map_build::Settings;
use modules::Registry;
use net_api::LocalNetwork;
use physics_api::PlayerState;
use project::{MachineSettings, Workspace};
use render_api::{Frame, Image, Overlay, Renderers, Target};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr};
use std::rc::Rc;
use std::time::{Duration, Instant};
use world::{EntityTypes, World};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

pub fn commands() -> [Command; 3] {
    [
        Command::read_only(
            "compile-map",
            "Compiles a map with its light, as the game does when it opens one, and says what is \
             in it. Writes no file to the project, but keeps the light on this computer, so \
             that the game opens the map faster.",
            compile_map,
        ),
        Command::read_only(
            "run-game",
            "Plays a map without a window, faster than real time, and says where the player got.",
            run_game,
        ),
        Command::changes_project(
            "screenshot",
            "Compiles a map and saves a picture of it as a new PNG file. Needs no graphics card.",
            screenshot,
        ),
    ]
}

/// A map, wherever it comes from.
struct Loaded {
    /// The name that errors and results use.
    file: String,
    name: String,
    map: Map,
    checksum: u64,
    physics: physics_api::Backend,
    assets: Assets,
    registry: Registry,
}

/// The modules start afresh for each command, so that none sees what another
/// left behind.
fn load(context: &Context, folder: Option<String>, map: Option<String>) -> Result<Loaded, Error> {
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let workspace = context.get::<Workspace>()?;
    let project = folder.as_deref().map(|folder| workspace.open(folder));
    let maps = Maps {
        project: project.transpose()?,
    };
    let name = map.unwrap_or_else(|| maps.start().into());
    let format = registry.take().map_err(Error::failed)?;
    let physics = registry.take().map_err(Error::failed)?;
    let loaded = maps.load(format, physics, &name);
    let (file, loaded) = match folder {
        Some(folder) => (
            format!("{folder}/{name}"),
            loaded.map_err(|error| error.inside(&folder)),
        ),
        None => (name.clone(), loaded),
    };
    let (map, checksum) = loaded?;
    // A program may have no importers.
    let assets = maps.assets(registry.take().unwrap_or_default());
    Ok(Loaded {
        file,
        name,
        map,
        checksum,
        physics,
        assets: assets.map_err(Error::failed)?,
        registry,
    })
}

#[derive(Deserialize, JsonSchema)]
struct CompileMap {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    /// How to calculate the light: full, as the game shows it, or preview, which
    /// is coarse and much faster.
    #[serde(default)]
    quality: Quality,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum Quality {
    Preview,
    #[default]
    Full,
}

impl From<Quality> for Settings {
    fn from(quality: Quality) -> Self {
        Self::new(match quality {
            Quality::Preview => map_build::Quality::Preview,
            Quality::Full => map_build::Quality::Full,
        })
    }
}

#[derive(Serialize, JsonSchema)]
struct Compiled {
    /// The map that was compiled.
    map: String,
    /// Boxes and wedges.
    shapes: usize,
    /// Lights.
    lights: usize,
    /// Places where players appear.
    spawns: usize,
    /// Entities that this program knows.
    entities: usize,
    /// Triangles that can be seen.
    triangles: usize,
    /// Pictures that hold the light.
    lightmaps: usize,
    /// How long it took, mostly for the light. Much less if this computer has
    /// kept the light from before.
    seconds: f64,
    /// Areas that the map was split into, along its walls. From each of them,
    /// the game only draws those that may be visible.
    areas: usize,
    /// Parts of the map that don't work, though the rest does. At most 20
    /// about entities.
    warnings: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct Warning {
    /// The map, or a material or texture that it uses.
    file: String,
    /// Line in the file, if it is known.
    line: Option<usize>,
    /// What is wrong.
    message: String,
    /// What to do about it, if that is known.
    fix: Option<String>,
}

fn compile_map(context: &Context, input: CompileMap) -> Result<Compiled, Error> {
    let folder = input.folder.clone();
    let mut loaded = load(context, input.folder, input.map)?;
    let map = &loaded.map;
    let refused = |message: &str, fix: Option<&str>| Error::Failed {
        message: message.into(),
        file: Some(loaded.file.clone()),
        line: None,
        fix: fix.map(String::from),
    };
    let start = Instant::now();
    let settings = input.quality.into();
    let contents = Contents::load(map, &loaded.assets, settings, |_| true).map_err(|error| {
        let fix = "use fewer textures, or make them smaller";
        refused(&error, (error == TOO_MANY_TEXTURES).then_some(fix))
    })?;
    let seconds = (start.elapsed().as_secs_f64() * 1000.0).round() / 1000.0;
    // A game may have no entity types.
    let types: EntityTypes = loaded.registry.take().unwrap_or_default();
    let mut world = World::new(types, TICK);
    let skipped = game_server::create_entities(&mut world, map);
    let mut warnings = Vec::new();
    for (file, error) in contents.problems() {
        let (line, message, fix) = match error {
            assets::Error::Other(mistake) => (mistake.line, mistake.message, mistake.fix),
            assets::Error::Missing => {
                let fix = "add the file, or use another name where it is used";
                (None, error.to_string(), Some(fix.into()))
            }
            assets::Error::Unreadable(_) => (None, error.to_string(), None),
        };
        warnings.push(Warning {
            file: match &folder {
                Some(folder) => format!("{folder}/{file}"),
                None => file.into(),
            },
            line,
            message,
            fix,
        });
    }
    warnings.extend(map_visibility::find_leak(map).map(|leak| {
        let [x, y, z] = leak.to_array().map(|n| (n * 10.0).round() / 10.0);
        Warning {
            file: loaded.file.clone(),
            line: None,
            message: format!("the map is open to the outside at {x} {y} {z}"),
            fix: Some(
                "close the hole there with a shape, or ignore this if it is meant to be open"
                    .into(),
            ),
        }
    }));
    warnings.extend(skipped.first.iter().map(|warning| Warning {
        file: loaded.file.clone(),
        line: map.entities[warning.entity].line,
        message: warning.error.to_string(),
        fix: None,
    }));
    let movers = map.movers.iter();
    let level = &contents.level;
    Ok(Compiled {
        shapes: map.brushes.len() + movers.map(|m| m.brushes.len()).sum::<usize>(),
        lights: map.lights.len(),
        spawns: map.spawns.len(),
        entities: world.ids().count(),
        triangles: level.parts.iter().map(|p| p.indices.len() / 3).sum(),
        lightmaps: level.pages.len(),
        seconds,
        areas: level.visibility.areas(),
        warnings,
        map: loaded.file,
    })
}

#[derive(Deserialize, JsonSchema)]
struct RunGame {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    /// What the player does, in this order. Stands still for 3 seconds unless
    /// given.
    #[serde(default = "stand_still")]
    #[schemars(length(min = 1, max = 100))]
    moves: Vec<Move>,
}

fn stand_still() -> Vec<Move> {
    vec![Move {
        seconds: 3.0,
        forward: 0.0,
        side: 0.0,
        facing: None,
        jump: false,
        duck: false,
    }]
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Move {
    /// How long.
    #[schemars(range(min = 0.0, max = 60.0))]
    seconds: f32,
    /// From -1, full speed backwards, to 1.
    #[serde(default)]
    #[schemars(range(min = -1.0, max = 1.0))]
    forward: f32,
    /// From -1, full speed to the left, to 1.
    #[serde(default)]
    #[schemars(range(min = -1.0, max = 1.0))]
    side: f32,
    /// Direction in degrees, as in maps. As before unless given, and at first
    /// as the spawn faces.
    #[serde(default)]
    #[schemars(range(min = -360.0, max = 360.0))]
    facing: Option<f32>,
    /// Holds the key to jump.
    #[serde(default)]
    jump: bool,
    /// Holds the key to duck.
    #[serde(default)]
    duck: bool,
}

#[derive(Serialize, JsonSchema)]
struct Played {
    /// The map that was played.
    map: String,
    /// Where the player appeared.
    start: Place,
    /// Where the player was after each move.
    after: Vec<Place>,
}

#[derive(Serialize, JsonSchema)]
struct Place {
    /// The middle of the feet, in metres.
    position: [f64; 3],
    /// Whether the player stands on something.
    on_ground: bool,
    /// What that is made of, if its material says so. Sounds and effects will
    /// depend on it.
    surface: Option<String>,
}

/// To the millimetre.
fn rounded(position: Vec3) -> [f64; 3] {
    let round = |n: f32| (f64::from(n) * 1000.0).round() / 1000.0;
    position.to_array().map(round)
}

fn run_game(context: &Context, input: RunGame) -> Result<Played, Error> {
    let mut loaded = load(context, input.folder, input.map)?;
    let LocalNetwork(network) = loaded.registry.take().map_err(Error::failed)?;
    let any = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let open = || network.open(any).map_err(Error::failed);

    let transport = open()?;
    let address = transport.address().map_err(Error::failed)?;
    let config = game_server::Config {
        map: &loaded.map,
        map_name: loaded.name,
        map_checksum: loaded.checksum,
        max_players: 1,
        entity_types: loaded.registry.take().unwrap_or_default(),
    };
    let mut server = Server::new(transport, loaded.physics, config).map_err(Error::failed)?;
    let (map, checksum) = (Rc::new(loaded.map), loaded.checksum);
    let textures = map.textures.clone();
    let place = |player: &PlayerState, ground: Option<usize>| Place {
        position: rounded(player.position),
        on_ground: player.on_ground,
        surface: ground.and_then(|ground| {
            let material = content::material(&loaded.assets, textures.get(ground)?);
            material.get().surface.clone()
        }),
    };
    let load_map = move |_: &str| Ok(((*map).clone(), checksum));
    let session = Session::new(open()?, address, loaded.physics, Box::new(load_map));
    let mut session = session.map_err(Error::failed)?;

    let mut now = Duration::ZERO;
    // Returns the player, what it stands on, and which way the spawn faces, once
    // joined.
    let mut step = |command| -> Result<Option<(PlayerState, Option<usize>, f32)>, Error> {
        now += TICK;
        server.update(now);
        session.update(now, command).map_err(Error::failed)?;
        let (player, map) = (session.player().copied(), session.map());
        Ok(player
            .zip(map)
            .map(|(player, (_, facing))| (player, session.ground(), facing)))
    };
    let mut command = physics_api::Command::default();
    // Fails by itself if the server does not answer.
    let (mut player, mut ground, facing) = loop {
        if let Some(joined) = step(command)? {
            break joined;
        }
    };
    command.yaw = facing;
    let start = place(&player, ground);
    let mut after = Vec::new();
    for held in input.moves {
        command = physics_api::Command {
            forward: (held.forward * 127.0) as i8,
            side: (held.side * 127.0) as i8,
            yaw: held.facing.map_or(command.yaw, f32::to_radians),
            jump: held.jump,
            duck: held.duck,
            ..command
        };
        for _ in 0..(held.seconds * TICKS_PER_SECOND as f32).round() as u32 {
            if let Some(now) = step(command)? {
                (player, ground, _) = now;
            }
        }
        after.push(place(&player, ground));
    }
    Ok(Played {
        map: loaded.file,
        start,
        after,
    })
}

#[derive(Deserialize, JsonSchema)]
struct Screenshot {
    /// The new file, such as my-game/room.png. Never replaces one.
    output: String,
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    /// Where the camera is, in metres. At the eyes of the first spawn unless given.
    #[serde(default)]
    position: Option<[f32; 3]>,
    /// Where the camera looks, in degrees, as in maps. As the first spawn does
    /// unless given.
    #[serde(default)]
    #[schemars(range(min = -360.0, max = 360.0))]
    facing: Option<f32>,
    /// How far up the camera looks, in degrees.
    #[serde(default)]
    #[schemars(range(min = -89.0, max = 89.0))]
    pitch: f32,
    /// How many seconds textures have been scrolling.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 3600.0))]
    time: f32,
    /// The only renderer to use, such as soft, which needs no graphics card.
    /// The one in machine.toml unless given, or else the first that works.
    #[serde(default)]
    renderer: Option<String>,
    /// How to calculate the light: full, as the game shows it, or preview, which
    /// is coarse and much faster.
    #[serde(default)]
    quality: Quality,
}

#[derive(Serialize, JsonSchema)]
struct Saved {
    /// The new file.
    output: String,
    /// The map in the picture.
    map: String,
    /// Width in pixels.
    width: u32,
    /// Height in pixels.
    height: u32,
    /// The renderer that drew it.
    renderer: String,
    /// Where the camera was.
    position: [f64; 3],
    /// Areas that the map was split into, along its walls.
    areas: usize,
    /// Areas that may be visible from the camera, in any direction. The others
    /// are not drawn.
    visible_areas: usize,
    /// Triangles of the map.
    triangles: usize,
    /// Triangles that were drawn: those in visible areas that may be in the
    /// picture.
    drawn_triangles: usize,
}

fn screenshot(context: &mut Context, input: Screenshot) -> Result<Saved, Error> {
    if !input.output.ends_with(".png") {
        return Err(Error::InvalidInput {
            problems: vec![Problem {
                field: "output".into(),
                expected: "a file name that ends in .png".into(),
                found: "another name".into(),
            }],
        });
    }
    let mut loaded = load(context, input.folder, input.map)?;
    let spawn = loaded.map.spawns.first();
    let spawn = spawn.ok_or_else(|| Error::failed("the map has no spawn"))?;
    let eyes = spawn.position + Vec3::Z * PlayerState::at(spawn.position).eye_height();
    let position = input.position.map_or(eyes, Vec3::from);
    let yaw = input.facing.map_or(spawn.yaw, f32::to_radians);
    let frame = Frame {
        camera: camera(position, yaw, input.pitch.to_radians()),
        clear: [0.0; 3],
        draws: &[],
        overlay: &Overlay::default(),
    };

    let renderers: Renderers = loaded.registry.take().map_err(Error::failed)?;
    let (image, renderer, statistics) = draw(
        &renderers,
        input.renderer,
        &loaded,
        frame,
        input.time,
        input.quality.into(),
    )?;
    let picture = encode(&image).map_err(Error::failed)?;
    let workspace = context.get::<Workspace>()?;
    workspace.write_new("output", &input.output, &picture)?;
    if let Ok(pictures) = context.get_mut::<Pictures>() {
        pictures.0.push(picture);
    }
    Ok(Saved {
        output: input.output,
        map: loaded.file,
        width: image.width,
        height: image.height,
        renderer: renderer.into(),
        position: rounded(position),
        areas: statistics.areas,
        visible_areas: statistics.visible_areas,
        triangles: statistics.triangles,
        drawn_triangles: statistics.drawn_triangles,
    })
}

fn draw(
    renderers: &Renderers,
    wanted: Option<String>,
    loaded: &Loaded,
    frame: Frame,
    time: f32,
    settings: Settings,
) -> Result<(Image, &'static str, Statistics), Error> {
    let wanted = match (wanted, project::user_folder()) {
        (None, Some(folder)) => {
            let machine: MachineSettings = project::load(&folder)?;
            machine.renderer.map(|name| name.to_string())
        }
        (wanted, _) => wanted,
    };
    let target = Target::Offscreen {
        width: WIDTH,
        height: HEIGHT,
    };
    let opened = renderers.open(wanted.as_deref(), target);
    let mut renderer = opened.map_err(|error| {
        let known: Vec<_> = renderers.0.iter().map(|b| b.name).collect();
        Error::Failed {
            message: error.to_string(),
            file: None,
            line: None,
            fix: Some(format!("use another renderer: {}", known.join(" or "))),
        }
    })?;
    let info = renderer.info();
    tracing::info!(
        renderer = info.backend,
        device = info.device,
        "renderer ready"
    );
    let contents = Contents::load(&loaded.map, &loaded.assets, settings, |_| true);
    let contents = contents.map_err(Error::failed)?;
    let scene = Scene::new(renderer.as_mut(), contents).map_err(Error::failed)?;
    let view = View::new(&frame.camera, WIDTH as f32 / HEIGHT as f32);
    let draws = &scene.draws(Some(&view), &[], &[], Duration::from_secs_f32(time));
    renderer
        .render(&Frame {
            draws,
            clear: scene.background,
            ..frame
        })
        .and_then(|()| renderer.capture())
        .map(|image| (image, info.backend, scene.statistics(&view, &[])))
        .map_err(Error::failed)
}

fn encode(image: &Image) -> Result<Vec<u8>, png::EncodingError> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&image.rgba)?;
    writer.finish()?;
    Ok(bytes)
}
