// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saves pictures of a map, at rest or while a game plays.

use crate::command_line::wrong;
use crate::maps::{Loaded, Quality, load, rounded};
use crate::play::{Game, Move, Place, check_moves};
use crate::still_lights::lights_of;
use animations::Ground;
use assets::Assets;
use camera_api::{Cameras, Placement, Player};
use commands::{Context, Error, Pictures};
use content::Found;
use controls::Does;
use debug_shapes::{Board, MAX_VIEWS, Shape, Views};
use game_client::carried_lights::HeardLight;
use game_client::crosshair;
use game_client::effects::Effects;
use game_client::flights::Shown;
use game_client::hands::Hands;
use game_client::invisible::{Invisible, Moment};
use game_client::loading::Contents;
use game_client::pieces::Pieces;
use game_client::scene::{Figure, Scene, Statistics, camera};
use game_client::view::View;
use game_client::views;
use game_client::wireframe::{self, Wireframe};
use glam::Vec3;
use hitboxes::Body;
use map_api::Map;
use physics_api::{PlayerState, Pose};
use project::{MachineSettings, NewFile, Workspace};
use render_api::{Frame, Image, Renderer, Renderers, Target};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use settings::{Value, name};
use std::collections::HashSet;
use std::fmt;
use std::mem;
use std::sync::Arc;
use std::time::Duration;
use texts::Translation;
use ui::{Font, Ui};
use view_scripts::{Pressed, ViewScripts};
use world::{ScreenPlace, ScreenText};

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
pub const OFFSCREEN: Target = Target::Offscreen {
    width: WIDTH,
    height: HEIGHT,
};

pub fn usual_size() -> [u32; 2] {
    [WIDTH, HEIGHT]
}

#[derive(Deserialize, JsonSchema)]
pub struct Screenshot {
    /// The picture after all moves.
    #[serde(flatten)]
    last: Shot,
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    /// Where the player starts instead of a player start, as in run-game.
    #[serde(default)]
    start: Option<Place>,
    /// What the player does first, as in run-game. Unless given, nothing in the
    /// map has moved yet.
    #[serde(default)]
    #[schemars(length(max = 100))]
    moves: Vec<Move>,
    /// More pictures from the same game.
    #[serde(default)]
    #[schemars(length(max = 8))]
    also: Vec<EarlierShot>,
    /// Draws lines and labels for what nobody sees in the game: collision (what
    /// players bump into), hitboxes (where lines hit the player: red is the head,
    /// orange the chest, yellow the stomach, green the arms and blue the legs),
    /// skeletons (the bones of the player), triggers (areas that do something to
    /// whoever enters them), sounds (where they began in the last seconds), lights,
    /// paths, aim (how the server judged what players aimed at) and scripts (what
    /// the scripts draw). Modules can add others. A game runs for a fraction of a
    /// second first, and hitboxes and skeletons need a picture that the player is in.
    #[serde(default)]
    #[schemars(length(max = MAX_VIEWS))]
    show: Vec<String>,
    /// How many seconds textures have been scrolling when the moves start.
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
    /// Shows texts in this language of the project, such as de, or as they are
    /// written unless given.
    #[serde(default)]
    language: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct EarlierShot {
    /// How many of the moves come before the picture.
    #[schemars(range(min = 0, max = 100))]
    after: usize,
    #[serde(flatten)]
    shot: Shot,
}

#[derive(Deserialize, JsonSchema)]
struct Shot {
    /// The new file, such as my-game/room.png. Never replaces one.
    output: String,
    /// Where the camera is, in metres. Unless given, at the eyes of the player,
    /// who starts at the first spawn. From elsewhere, the player is in the
    /// picture too if there are moves.
    #[serde(default)]
    position: Option<[f32; 3]>,
    /// Where the camera looks, in degrees, as in maps. As the player does unless
    /// given.
    #[serde(default)]
    #[schemars(range(min = -360.0, max = 360.0))]
    facing: Option<f32>,
    /// How far up the camera looks, in degrees.
    #[serde(default)]
    #[schemars(range(min = -89.0, max = 89.0))]
    pitch: f32,
    /// The camera to see the player with, instead of a position: first_person,
    /// follow or shoulder. Then `facing` and `pitch` are where the player looks,
    /// and the picture has a crosshair.
    #[serde(default)]
    camera: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct Saved {
    /// The map in the pictures.
    map: String,
    /// Width in pixels.
    width: u32,
    /// Height in pixels.
    height: u32,
    /// The renderer that drew them.
    renderer: String,
    /// The picture after all moves.
    #[serde(flatten)]
    last: Taken,
    /// The other pictures, in the order they were asked for.
    also: Vec<Taken>,
}

#[derive(Serialize, JsonSchema)]
struct Taken {
    /// The new file.
    output: String,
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

pub fn screenshot(context: &mut Context, input: Screenshot) -> Result<Saved, Error> {
    // The last picture comes last.
    let mut shots: Vec<(String, usize, Shot)> = Vec::new();
    for (i, EarlierShot { after, shot }) in input.also.into_iter().enumerate() {
        if after > input.moves.len() {
            return Err(wrong(
                &format!("also[{i}].after"),
                &format!("at most the number of moves, {}", input.moves.len()),
                &after.to_string(),
            ));
        }
        shots.push((format!("also[{i}].output"), after, shot));
    }
    shots.push(("output".into(), input.moves.len(), input.last));
    let mut names = HashSet::new();
    for (field, _, shot) in &shots {
        if !shot.output.ends_with(".png") {
            let expected = "a file name that ends in .png";
            return Err(wrong(field, expected, "another name"));
        }
        if !names.insert(&shot.output) {
            let expected = "another name for each picture";
            return Err(wrong(field, expected, "the same name twice"));
        }
    }

    let mut loaded = load(context, input.folder, input.map)?;
    check_moves(&input.moves, &loaded.controls)?;
    if let Some(language) = input.language {
        let set = loaded
            .settings
            .set(name::LANGUAGE, Value::Text(language.clone()));
        if set.is_err() {
            let languages: Vec<_> = loaded.texts.languages().map(|(code, _)| code).collect();
            return Err(wrong("language", &languages.join(" or "), &language));
        }
    }
    let cameras: Cameras = loaded.registry.take().unwrap_or_default();
    for (field, _, shot) in &shots {
        let field = field.replace("output", "camera");
        let Some(name) = &shot.camera else { continue };
        if cameras.get(name).is_none() {
            let expected = cameras.names().join(" or ");
            return Err(wrong(&field, &expected, name));
        }
        if shot.position.is_some() {
            return Err(wrong(&field, "a camera or a position", "both"));
        }
    }
    let views: Views = loaded.registry.take().unwrap_or_default();
    for (i, name) in input.show.iter().enumerate() {
        if !views.0.iter().any(|view| view.name == name) {
            let known: Vec<_> = views.0.iter().map(|view| view.name).collect();
            return Err(wrong(&format!("show[{i}]"), &known.join(" or "), name));
        }
    }
    let renderers: Renderers = loaded.registry.take().map_err(Error::failed)?;
    let mut renderer = open(&renderers, input.renderer, OFFSCREEN)?;
    let settings = input.quality.into();
    let contents = Contents::load(&loaded.map, &loaded.assets, settings, |_| true);
    let contents = contents.map_err(Error::failed)?;
    let mut scene = Scene::new(renderer.as_mut(), contents).map_err(Error::failed)?;

    let mut ui = ui_of(&loaded.assets);

    let mut now = Now::at_rest(&loaded, Duration::from_secs_f32(input.time))?;
    now.view_scripts = mem::take(&mut loaded.view_scripts);
    // A camera of the game needs a player to look at, and shapes need the server.
    let has_player = !input.moves.is_empty()
        || input.start.is_some()
        || !input.show.is_empty()
        || shots.iter().any(|s| s.2.camera.is_some());
    let mut game = match has_player {
        true => Some(Game::start(&mut loaded, input.start, &input.show)?),
        false => {
            let lights = lights_of(&loaded.entity_types, &loaded.map);
            now.lights = lights.iter().filter_map(|light| light.heard(&[])).collect();
            None
        }
    };
    let mut lines = match input.show.is_empty() {
        true => None,
        false => Some(Lines {
            wireframe: Wireframe::new(renderer.as_mut()).map_err(Error::failed)?,
            invisible: Invisible::default(),
            map: &loaded.map,
            body: Body::load(&loaded.assets),
            views: &input.show,
            shapes: Vec::new(),
        }),
    };
    // Gets what modules draw while the game plays.
    let mut board = Board::default();
    board.show(input.show.iter().cloned());
    let mut order: Vec<usize> = (0..shots.len()).collect();
    order.sort_by_key(|&i| shots[i].1);
    let mut order = order.into_iter().peekable();
    let mut pictures: Vec<_> = shots.iter().map(|_| None).collect();
    for done in 0..=input.moves.len() {
        if let Some(game) = &game {
            now.follow(game);
            scene
                .load_items(renderer.as_mut(), &loaded.assets, now.figure.as_slice())
                .map_err(Error::failed)?;
            scene
                .load_flights(renderer.as_mut(), &loaded.assets, &now.flights)
                .map_err(Error::failed)?;
        }
        if let (Some(lines), Some(game)) = (&mut lines, &game) {
            let all = board.shapes().map(|(_, shape)| shape);
            lines.shapes = all.chain(game.session.shapes()).cloned().collect();
        }
        scene.set_time(now.time);
        while let Some(i) = order.next_if(|&i| shots[i].1 == done) {
            scene
                .set_light(renderer.as_mut(), &now.lamps, &now.movers)
                .map_err(Error::failed)?;
            let shot = &shots[i].2;
            let camera = shot.camera.as_ref().and_then(|name| cameras.get(name));
            let physics = game.as_ref().and_then(|game| game.session.physics());
            let placement = match (camera, physics) {
                (Some(camera), Some(physics)) => {
                    let player = now.player(shot);
                    Some((camera.create)().place(&player, physics, 0.0))
                }
                _ => None,
            };
            let ground = game
                .as_ref()
                .and_then(|game| game.session.map_ground(now.clock));
            pictures[i] = Some(take(
                renderer.as_mut(),
                &mut ui,
                (
                    &mut scene,
                    ground.as_ref().map(|ground| ground as &dyn Ground),
                ),
                lines.as_mut(),
                &now,
                shot,
                placement,
            )?);
        }
        if let (Some(game), Some(held)) = (&mut game, input.moves.get(done)) {
            let is_held = |held: &Move, name: &str| held.actions.iter().any(|held| held == name);
            let before = done.checked_sub(1).and_then(|last| input.moves.get(last));
            // Until the view scripts have heard of it.
            let mut is_new = true;
            let began = game.now;
            game.play(held, |session, command, time| {
                board.begin(time);
                board.collect(|| {
                    let figure = session.own_figure(time, command.yaw, command.pitch);
                    let item = figure.as_ref().and_then(|figure| figure.item.as_ref());
                    let (kick, tilt) = session.take_item_turns();
                    now.hands.use_item(kick, tilt);
                    now.hands.follow(item, command.yaw, command.pitch, time);
                    now.effects.follow(session, time);
                    if now.view_scripts.is_due(time) {
                        let actions = views::actions(&loaded.controls, |name, _| {
                            let was_held = before.is_some_and(|before| is_held(before, name));
                            let is_held = is_held(held, name);
                            let was_pressed = is_new && is_held && !was_held;
                            Pressed {
                                is_held,
                                was_pressed,
                            }
                        });
                        let settings = &loaded.settings;
                        if let Some(known) =
                            views::known(session, actions, settings, &now.translation)
                        {
                            now.view_scripts.run(known, time);
                            is_new = false;
                        }
                    }
                    if debug_shapes::is_on(debug_shapes::SOUNDS) {
                        for sound in session.take_sounds() {
                            game_client::invisible::show_sound(&sound);
                        }
                    }
                    now.flights.follow(session, time);
                    now.pieces
                        .follow(session, time, |texture| scene.made_of(texture));
                })
            })?;
            now.time += game.now - began;
        }
    }

    let (mut files, mut also) = (Vec::new(), Vec::new());
    for ((field, _, shot), picture) in shots.into_iter().zip(pictures.into_iter().flatten()) {
        let (bytes, taken) = picture;
        files.push(NewFile {
            input: field,
            path: shot.output,
            bytes,
        });
        also.push(taken);
    }
    context.get::<Workspace>()?.write_new(&files)?;
    if let Ok(shown) = context.get::<Pictures>() {
        // The result starts with the last one.
        files.rotate_right(1);
        for file in files {
            shown.add(file.path, file.bytes);
        }
    }
    let last = also.pop();
    Ok(Saved {
        map: loaded.file,
        width: WIDTH,
        height: HEIGHT,
        renderer: renderer.info().backend.into(),
        last: last.ok_or_else(|| Error::failed("nothing was drawn"))?,
        also,
    })
}

/// With the font of the project.
pub fn ui_of(assets: &Assets) -> Ui {
    let mut ui = Ui::new();
    let own_font = (*Font::built_in()).clone();
    let font = Found::new(assets, Font::NAME.into(), Some(own_font));
    ui.set_font(font.get().clone());
    ui
}

/// For pictures with debugging views.
struct Lines<'a> {
    wireframe: Wireframe,
    invisible: Invisible,
    map: &'a Map,
    body: Body,
    views: &'a [String],
    /// Those of this moment that no picture has to find: from the server, and from what ran
    /// in the last tick.
    shapes: Vec<Shape>,
}

impl Lines<'_> {
    /// All shapes for a picture with these players.
    fn all(
        &mut self,
        now: &Now,
        figures: &[Figure],
        ground: Option<&dyn Ground>,
        eye: Vec3,
    ) -> Vec<Shape> {
        let mut board = Board::default();
        board.show(self.views.iter().cloned());
        let moment = Moment {
            map: self.map,
            movers: &now.movers,
            lamps: &now.lamps,
            strengths: &now.strengths,
            figures,
            body: &self.body,
            ground,
            eye,
        };
        board.collect(|| self.invisible.draw(&moment));
        let found = board.shapes().map(|(_, shape)| shape);
        found.chain(&self.shapes).cloned().collect()
    }
}

/// A moment of the game.
struct Now {
    eye: Vec3,
    yaw: f32,
    /// What the player sees instead, while a script lets them see from elsewhere.
    elsewhere: Option<Placement>,
    /// How long textures have been scrolling.
    time: Duration,
    movers: Vec<Pose>,
    /// The share of its light that each lamp gives.
    lamps: Vec<f32>,
    strengths: Vec<f32>,
    /// Those of entities and players.
    lights: Vec<HeardLight>,
    /// The player, once there is one.
    figure: Option<Figure>,
    /// Bodies that were left behind, because nobody else plays.
    others: Vec<Figure>,
    hands: Hands,
    /// Of what broke.
    pieces: Pieces,
    flights: Shown,
    effects: Effects,
    texts: Vec<(ScreenPlace, ScreenText)>,
    translation: Arc<Translation>,
    view_scripts: ViewScripts,
    /// What the project calls it.
    use_key: Option<controls::Key>,
    /// Whether the use key is held, if it reaches something.
    usable: Option<bool>,
    /// By the clock of the effects.
    clock: Duration,
}

impl Now {
    /// The map as it was made, from its first spawn.
    fn at_rest(loaded: &Loaded, time: Duration) -> Result<Self, Error> {
        let spawn = loaded.map.spawns.first();
        let spawn = spawn.ok_or_else(|| Error::failed("the map has no spawn"))?;
        Ok(Self {
            eye: spawn.position + Vec3::Z * PlayerState::at(spawn.position).eye_height(),
            yaw: spawn.yaw,
            elsewhere: None,
            time,
            movers: Vec::new(),
            lamps: Vec::new(),
            strengths: Vec::new(),
            lights: Vec::new(),
            figure: None,
            others: Vec::new(),
            hands: Hands::default(),
            pieces: Pieces::default(),
            flights: Shown::default(),
            effects: Effects::default(),
            texts: Vec::new(),
            translation: loaded.texts.translation(&loaded.settings.language()),
            view_scripts: ViewScripts::default(),
            use_key: loaded.controls.key_that(Does::Use),
            usable: None,
            clock: Duration::ZERO,
        })
    }

    fn player(&self, shot: &Shot) -> Player {
        Player {
            feet: self.figure.as_ref().map_or(self.eye, |f| f.position),
            eye: self.eye,
            yaw: shot.facing.map_or(self.yaw, f32::to_radians),
            pitch: shot.pitch.to_radians(),
        }
    }

    fn follow(&mut self, game: &Game) {
        let now = game.end_of_tick();
        self.clock = now;
        self.eye = game.session.eye(now).unwrap_or(self.eye);
        self.yaw = game.command.yaw;
        let camera = game.session.controlled_camera(now);
        self.elsewhere = camera.map(|position| Placement {
            position,
            yaw: game.command.yaw,
            pitch: game.command.pitch,
            shows_player: true,
        });
        self.movers = game.session.shown_movers(now);
        self.lamps = game.session.lamps();
        self.strengths = game.session.strengths();
        self.lights = (game.session).lights(now, [game.command.yaw, game.command.pitch]);
        self.usable = game.session.usable().map(|_| game.command.use_key);
        self.texts = game.session.texts().to_vec();
        self.figure = game.session.own_figure(now, self.yaw, game.command.pitch);
        self.others = game.session.figures(now);
    }
}

/// The one in machine.toml unless one is wanted.
pub fn wanted_renderer(wanted: Option<String>) -> Result<Option<String>, Error> {
    let (None, Some(folder)) = (&wanted, project::user_folder()) else {
        return Ok(wanted);
    };
    let machine: MachineSettings = project::load(&folder)?;
    Ok(machine.renderer.map(|name| name.to_string()))
}

/// `known` are the names of all renderers.
pub fn cannot_open(error: impl fmt::Display, known: &[&str]) -> Error {
    Error::Failed {
        message: error.to_string(),
        file: None,
        line: None,
        fix: Some(format!("use another renderer: {}", known.join(" or "))),
    }
}

/// Takes the renderer in machine.toml unless one is wanted.
pub fn open(
    renderers: &Renderers,
    wanted: Option<String>,
    target: Target,
) -> Result<Box<dyn Renderer>, Error> {
    let wanted = wanted_renderer(wanted)?;
    let opened = renderers.open(wanted.as_deref(), target);
    let renderer = opened.map_err(|error| {
        let known: Vec<_> = renderers.0.iter().map(|b| b.name).collect();
        cannot_open(error, &known)
    })?;
    let info = renderer.info();
    tracing::info!(
        renderer = info.backend,
        device = info.device,
        "renderer ready"
    );
    Ok(renderer)
}

/// Returns a PNG file, and what is in it. `placement` is that of a camera of the
/// game, and the ground is what the player stands on.
fn take(
    renderer: &mut dyn Renderer,
    ui: &mut Ui,
    (scene, ground): (&mut Scene, Option<&dyn Ground>),
    mut lines: Option<&mut Lines>,
    now: &Now,
    shot: &Shot,
    placement: Option<Placement>,
) -> Result<(Vec<u8>, Taken), Error> {
    let Player { yaw, pitch, .. } = now.player(shot);
    let elsewhere = now.elsewhere.filter(|_| shot.position.is_none());
    let placement = elsewhere.or(placement).unwrap_or(Placement {
        position: shot.position.map_or(now.eye, Vec3::from),
        yaw,
        pitch,
        // From the player's own eyes, the figure would hide everything.
        shows_player: shot.position.is_some(),
    });
    let position = placement.position;
    let screen = ui.begin([WIDTH, HEIGHT], 1.0);
    // Only the player sees the effects.
    let camera = match shot.position {
        Some(_) => camera(position, yaw, pitch),
        None => {
            now.effects.draw_flash(ui, screen, now.clock);
            let translation = &now.translation;
            if let (Some(key), Some(is_held)) = (now.use_key, now.usable) {
                views::use_hint(ui, screen, &translation.translate(key.name()), is_held);
            }
            views::texts(ui, screen, &now.texts, translation);
            views::shapes(ui, screen, now.view_scripts.shapes(), translation);
            if shot.camera.is_some() {
                crosshair(ui, screen);
            }
            now.effects
                .draw_messages(ui, screen, now.clock, translation);
            now.effects.camera(now.eye, &placement, now.clock)
        }
    };
    let view = View::new(&camera, WIDTH as f32 / HEIGHT as f32).with_rows(HEIGHT as f32);
    let mut figure = now.figure.clone().filter(|_| placement.shows_player);
    if let Some(figure) = figure.as_mut().filter(|_| shot.camera.is_some()) {
        (figure.yaw, figure.pitch) = (yaw, pitch);
    }
    let figures: Vec<_> = now.others.iter().cloned().chain(figure).collect();
    scene.set_moving_lights(&now.lights, &view);
    let scene = &*scene;
    let posed = scene.pose(&figures, ground);
    let mut draws = scene.draws(Some(&view), &posed, &now.movers, now.time);
    draws.extend(scene.piece_draws(Some(&view), &now.pieces));
    draws.extend(scene.flight_draws(Some(&view), &now.flights));
    if let Some(figure) = &now.figure {
        draws.extend(scene.held_draws(&now.hands, figure, now.eye, &placement, &camera));
    }
    let shapes = match &mut lines {
        Some(lines) => lines.all(now, &figures, ground, position),
        None => Vec::new(),
    };
    if let Some(Lines { wireframe, .. }) = lines {
        let [width, height] = [WIDTH, HEIGHT].map(|n| n as f32);
        draws.extend(wireframe.draws(&camera, height, width / height, shapes.iter()));
        wireframe::labels(ui, screen, &camera, shapes.iter());
    }
    let overlay = ui.finish(renderer).map_err(Error::failed)?;
    let frame = Frame {
        camera,
        area: None,
        clear: [0.0; 3],
        sky: scene.sky,
        fog: scene.fog(camera.position),
        draws: &draws,
        overlay,
        lights: scene.moving_lights(),
    };
    let image = renderer.render(&frame).and_then(|()| renderer.capture());
    let png = encode(&image.map_err(Error::failed)?).map_err(Error::failed)?;
    let Statistics {
        areas,
        visible_areas,
        triangles,
        drawn_triangles,
    } = scene.statistics(&view, &now.movers);
    let taken = Taken {
        output: shot.output.clone(),
        position: rounded(position),
        areas,
        visible_areas,
        triangles,
        drawn_triangles,
    };
    Ok((png, taken))
}

/// Without the alpha channel, which says nothing here and takes a tenth of the file.
pub fn encode(image: &Image) -> Result<Vec<u8>, png::EncodingError> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header()?;
    let rgb: Vec<u8> = (image.rgba.as_chunks::<4>().0.iter())
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect();
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    Ok(bytes)
}
