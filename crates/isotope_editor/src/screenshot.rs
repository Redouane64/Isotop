// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saves pictures of a map, at rest or while a game plays.

use crate::command_line::wrong;
use crate::maps::{Loaded, Quality, load, rounded};
use crate::menu_picture;
use crate::plans::{MAX_PLAYERS, Plan};
use crate::play::{Game, Move, Place, Seat, Watch, check_moves, check_together};
use crate::still_lights::lights_of;
use animations::Ground;
use assets::Assets;
use camera_api::{Cameras, Placement, Player};
use commands::{Context, Error, Pictures};
use controls::{Does, PlayerControls};
use debug_shapes::{Board, MAX_VIEWS, Shape, Views};
use game_client::carried_lights::HeardLight;
use game_client::crosshair;
use game_client::effects::Effects;
use game_client::flights::Shown;
use game_client::fonts::Fonts;
use game_client::hands::Hands;
use game_client::invisible::{Invisible, Moment};
use game_client::loading::Contents;
use game_client::pieces::Pieces;
use game_client::scene::{Figure, Scene, Statistics, camera};
use game_client::screens::{Known, Screens};
use game_client::view::View;
use game_client::views;
use game_client::wireframe::{self, Wireframe};
use glam::Vec3;
use hitboxes::Body;
use map_api::Map;
use menus::{Heard, Menu, State};
use physics_api::{Command, PlayerState, Pose};
use project::{MachineSettings, NewFile, ShortName, Workspace};
use render_api::{Frame, Image, Renderer, Renderers, Target};
use requests::Request;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use settings::{Settings, Value, name};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::mem;
use std::sync::Arc;
use std::time::Duration;
use texts::Translation;
use ui::{Rect, Ui};
use view_scripts::{Pressed, ViewScripts};
use world::{HeardText, ListedPlayer, ScreenPlace, ScreenText};

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
/// Of the menu, before the picture is taken, so that it can scroll to the focus.
pub const MENU_FRAMES: usize = 3;

/// Pixels of all pictures of one call together: one picture of the largest size.
const MAX_PIXELS: u64 = 4096 * 4096;

pub fn usual_size() -> [u32; 2] {
    [WIDTH, HEIGHT]
}

/// Refuses pictures that are too much for one answer together.
fn check_pixels([width, height]: [u32; 2], pictures: usize) -> Result<(), Error> {
    let each = u64::from(width) * u64::from(height);
    if each.saturating_mul(pictures as u64) <= MAX_PIXELS {
        return Ok(());
    }
    let most = MAX_PIXELS / each.max(1);
    let expected =
        format!("at most {MAX_PIXELS} pixels in all pictures together, so {most} of this size");
    let found = format!("{pictures} pictures of {width} x {height}");
    Err(wrong("size", &expected, &found))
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
    /// Several players in the same game, as in run-game, instead of `start` and `moves`.
    #[serde(default)]
    #[schemars(length(max = MAX_PLAYERS))]
    players: Vec<Plan>,
    /// More pictures from the same game.
    #[serde(default)]
    #[schemars(length(max = 8))]
    also: Vec<EarlierShot>,
    /// Width and height of every picture in pixels. 1280 and 720 unless given.
    /// All pictures of a call together have at most 4096 x 4096 pixels.
    #[serde(default = "usual_size")]
    #[schemars(inner(range(min = 100, max = 4096)))]
    size: [u32; 2],
    /// Draws lines and labels for what nobody sees in the game: collision (what
    /// players bump into), hitboxes (where lines hit the player: red is the head,
    /// orange the chest, yellow the stomach, green the arms and blue the legs),
    /// skeletons (the bones of the player), triggers (areas that do something to
    /// whoever enters them), sounds (where they began in the last seconds, those
    /// that go on and their areas), lights,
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
    /// With several players, whose moves those are. The player whose eyes the picture is
    /// from, unless given. Two pictures after the same move are of the same moment.
    #[serde(default)]
    moves_of: Option<String>,
    #[serde(flatten)]
    shot: Shot,
}

#[derive(Deserialize, JsonSchema)]
struct Shot {
    /// The new file, such as my-game/room.png. Never replaces one, and makes the folders
    /// inside the project that are missing. Unless given, no file is saved, for callers
    /// that get the picture with the answer, as agents do.
    #[serde(default)]
    output: Option<String>,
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
    /// With several players, whose eyes the picture is from, or whom the camera of the game
    /// follows. The first one unless given.
    #[serde(default)]
    player: Option<String>,
    /// A menu of the project that is open over the game in this picture, such as pause for
    /// the file menus/pause.toml. It shows the players and messages of the game.
    #[serde(default)]
    menu: Option<String>,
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
    /// The new file, if one was asked for.
    output: Option<String>,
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
    check_pixels(input.size, input.also.len() + 1)?;
    // The last picture comes last.
    let mut shots: Vec<Wanted> = Vec::new();
    let plans = &input.players;
    for (i, earlier) in input.also.into_iter().enumerate() {
        let EarlierShot {
            after,
            moves_of,
            shot,
        } = earlier;
        let field = format!("also[{i}]");
        let eyes = number_of(plans, &format!("{field}.player"), shot.player.as_deref())?;
        let whose = match &moves_of {
            Some(name) => number_of(plans, &format!("{field}.moves_of"), Some(name))?,
            None => eyes,
        };
        let count = plans
            .get(whose)
            .map_or(input.moves.len(), |p| p.moves.len());
        if after > count {
            let expected = format!("at most the number of moves, {count}");
            return Err(wrong(
                &format!("{field}.after"),
                &expected,
                &after.to_string(),
            ));
        }
        shots.push(Wanted {
            field: format!("{field}."),
            at: At::Moves(whose, after),
            eyes,
            shot,
        });
    }
    let eyes = number_of(plans, "player", input.last.player.as_deref())?;
    if plans.get(eyes).is_some_and(|plan| plan.leaves) {
        let expected = "a player who is still there at the end";
        return Err(wrong("player", expected, &plans[eyes].name));
    }
    shots.push(Wanted {
        field: String::new(),
        at: At::End,
        eyes,
        shot: input.last,
    });
    let mut names = HashSet::new();
    for Wanted { field, shot, .. } in &shots {
        let field = &format!("{field}output");
        check_output(context, field, shot.output.as_deref())?;
        // Some systems take capital and small letters for the same.
        let name = shot.output.as_ref().map(|name| name.to_lowercase());
        if name.is_some_and(|name| !names.insert(name)) {
            let expected = "another name for each picture";
            return Err(wrong(field, expected, "the same name twice"));
        }
    }

    let folder = input.folder.clone();
    let mut loaded = load(context, input.folder, input.map)?;
    let wants_menu = shots.iter().any(|wanted| wanted.shot.menu.is_some());
    let (menus, broken) = match wants_menu {
        true => menus::load(loaded.project()),
        false => Default::default(),
    };
    for Wanted { field, shot, .. } in &shots {
        let (Some(menu), field) = (&shot.menu, format!("{field}menu")) else {
            continue;
        };
        let Some(folder) = &folder else {
            let expected = "nothing, because the engine's own maps have no menus";
            return Err(wrong(&field, expected, menu));
        };
        menu_picture::find(menus.keys(), broken.clone(), folder, &field, menu)?;
    }
    if input.players.is_empty() {
        check_moves(&input.moves, &loaded.controls)?;
    } else {
        let has_moves = !input.moves.is_empty();
        check_together(input.start.is_some(), has_moves, &input.players, &loaded)?;
    }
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
    for Wanted { field, shot, .. } in &shots {
        let field = format!("{field}camera");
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
    let [width, height] = input.size;
    let target = Target::Offscreen { width, height };
    let mut renderer = open(&renderers, input.renderer, target)?;
    let settings = input.quality.into();
    let contents = Contents::load(&loaded.map, &loaded.assets, settings, |_| true);
    let contents = contents.map_err(Error::failed)?;
    let scene = Scene::new(renderer.as_mut(), contents).map_err(Error::failed)?;

    // A camera of the game needs a player to look at, and shapes need the server.
    let has_player = !input.players.is_empty()
        || !input.moves.is_empty()
        || input.start.is_some()
        || !input.show.is_empty()
        || shots.iter().any(|wanted| wanted.shot.camera.is_some());
    let time = Duration::from_secs_f32(input.time);
    let mut viewers = BTreeMap::new();
    for wanted in &shots {
        if !viewers.contains_key(&wanted.eyes) {
            let scripts = match viewers.is_empty() {
                true => mem::take(&mut loaded.view_scripts),
                false => loaded.more_view_scripts(),
            };
            viewers.insert(
                wanted.eyes,
                Viewer::new(&loaded, scripts, time, &input.show, input.size)?,
            );
        }
    }
    let mut game = match has_player {
        true => {
            let plans = match input.players.is_empty() {
                true => vec![Plan::alone(input.start, input.moves)],
                false => input.players,
            };
            Some(Game::start(
                &mut loaded,
                plans,
                &input.show,
                Default::default(),
            )?)
        }
        false => {
            let lights = lights_of(&loaded.entity_types, &loaded.map);
            for viewer in viewers.values_mut() {
                let heard = lights.iter().filter_map(|light| light.heard(&[]));
                viewer.now.lights = heard.collect();
            }
            None
        }
    };
    let lines = match input.show.is_empty() {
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
    let mut photographer = Photographer {
        loaded: &loaded,
        ui: ui_of(&loaded.assets),
        pictures: shots.iter().map(|_| None).collect(),
        renderer,
        scene,
        lines,
        cameras,
        shots: &shots,
        viewers,
        time,
        size: input.size,
        menus,
        controls: PlayerControls::new(loaded.controls.clone(), None, None),
    };
    if let Some(game) = &mut game {
        game.run(&mut photographer)?;
    }
    let last = shots.len() - 1;
    for i in 0..shots.len() {
        // Without a game, nothing was taken on the way.
        if i == last || game.is_none() {
            photographer.take(i, game.as_ref())?;
        }
    }
    let Photographer {
        pictures, renderer, ..
    } = photographer;

    let (mut made, mut also) = (Vec::new(), Vec::new());
    for (wanted, picture) in shots.into_iter().zip(pictures) {
        let (bytes, taken) = picture.ok_or_else(|| Error::failed("a picture was not drawn"))?;
        made.push((wanted.field, wanted.shot.output, bytes));
        also.push(taken);
    }
    // The result starts with the last one.
    made.rotate_right(1);
    save(context, made)?;
    let last = also.pop();
    Ok(Saved {
        map: loaded.file,
        width,
        height,
        renderer: renderer.info().backend.into(),
        last: last.ok_or_else(|| Error::failed("nothing was drawn"))?,
        also,
    })
}

/// Refuses a name that is no PNG file, and a picture without a file that nobody would get.
pub fn check_output(context: &Context, field: &str, output: Option<&str>) -> Result<(), Error> {
    match output {
        Some(name) if name.ends_with(".png") => Ok(()),
        Some(_) => Err(wrong(
            field,
            "a file name that ends in .png",
            "another name",
        )),
        None if context.get::<Pictures>().is_ok() => Ok(()),
        None => {
            let expected = "the name of a new file, because nothing else gets the picture here";
            Err(wrong(field, expected, "nothing"))
        }
    }
}

/// Writes the pictures that have a file, all of them or none, and shows every picture to a
/// caller that can look at them. Each has the beginning of the names of its inputs, its
/// file and its contents, in the order of the result.
pub fn save(
    context: &Context,
    pictures: Vec<(String, Option<String>, Vec<u8>)>,
) -> Result<(), Error> {
    let files = pictures.iter().filter_map(|(field, output, bytes)| {
        Some(NewFile {
            input: format!("{field}output"),
            path: output.clone()?,
            bytes: bytes.clone(),
        })
    });
    let files: Vec<_> = files.collect();
    if !files.is_empty() {
        context.get::<Workspace>()?.write_new_in_folders(&files)?;
    }
    if let Ok(shown) = context.get::<Pictures>() {
        for (field, output, bytes) in pictures {
            // One without a file is named after its place in the input.
            let name = output.unwrap_or_else(|| format!("{field}picture"));
            shown.add(name, bytes);
        }
    }
    Ok(())
}

/// A picture to take.
struct Wanted {
    /// Its place in the input, as the beginning of the names of its fields.
    field: String,
    at: At,
    /// The number of the player whose eyes it is from.
    eyes: usize,
    shot: Shot,
}

/// The moment of a picture.
#[derive(PartialEq)]
enum At {
    /// After so many moves of the player with this number.
    Moves(usize, usize),
    End,
}

/// Which of the players has this name. The first one without a name, also for the only
/// player of a game.
fn number_of(plans: &[Plan], field: &str, name: Option<&str>) -> Result<usize, Error> {
    let Some(name) = name else {
        return Ok(0);
    };
    let found = plans.iter().position(|plan| plan.name == name);
    found.ok_or_else(|| {
        let names: Vec<_> = plans.iter().map(|plan| &*plan.name).collect();
        let expected = match names.is_empty() {
            true => "nothing, unless there are players".into(),
            false => names.join(" or "),
        };
        wrong(field, &expected, name)
    })
}

/// What the game of one player shows, like the client of a real game.
struct Viewer {
    now: Now,
    /// Gets what modules draw while the game plays.
    board: Board,
    /// The move that the view scripts have heard of last.
    heard: Option<usize>,
    /// Those of the project, for the view scripts that measure texts.
    fonts: view_scripts::Fonts,
    /// Of the pictures, in pixels.
    size: [u32; 2],
}

impl Viewer {
    fn new(
        loaded: &Loaded,
        view_scripts: ViewScripts,
        time: Duration,
        views: &[String],
        size: [u32; 2],
    ) -> Result<Self, Error> {
        let mut now = Now::at_rest(loaded, time)?;
        now.view_scripts = view_scripts;
        let mut board = Board::default();
        board.show(views.iter().cloned());
        Ok(Self {
            now,
            board,
            heard: None,
            fonts: Fonts::new(&loaded.assets).now(),
            size,
        })
    }

    /// Lets the view scripts draw once more, now that a menu is open over the game, so
    /// that they can leave out what would disturb below it.
    fn open_menu(&mut self, seat: &Seat, time: Duration, loaded: &Loaded, menu: &str) {
        let actions = views::actions(&loaded.controls, |_, _| Pressed {
            is_held: false,
            was_pressed: false,
        });
        let known = views::known(
            &seat.session,
            Some(menu),
            actions,
            &loaded.settings,
            &self.now.translation,
            view_scripts::Screen {
                size: glam::Vec2::from(self.size.map(|pixels| pixels as f32)),
                scale: 1.0,
                fonts: self.fonts.clone(),
            },
        );
        if let Some(known) = known {
            self.now.view_scripts.run(known, time);
        }
    }

    fn follow(&mut self, seat: &mut Seat, time: Duration, loaded: &Loaded, scene: &Scene) {
        let Self {
            now,
            board,
            heard,
            fonts,
            size,
        } = self;
        board.begin(time);
        board.collect(|| {
            let Command { yaw, pitch, .. } = seat.command;
            let figure = seat.session.own_figure(time, yaw, pitch);
            let item = figure.as_ref().and_then(|figure| figure.item.as_ref());
            let (kick, tilt) = seat.session.take_item_turns();
            now.hands.use_item(kick, tilt);
            now.hands.follow(item, yaw, pitch, time);
            now.effects.follow(&mut seat.session, time);
            if now.view_scripts.is_due(time) {
                let [held, before] = seat.held();
                let is_in = |held: Option<&Move>, name: &str| {
                    held.is_some_and(|held| held.actions.iter().any(|held| held == name))
                };
                // Until the scripts have heard of it.
                let is_new = *heard != Some(seat.done);
                let actions = views::actions(&loaded.controls, |name, _| {
                    let is_held = is_in(held, name);
                    Pressed {
                        is_held,
                        was_pressed: is_new && is_held && !is_in(before, name),
                    }
                });
                let known = views::known(
                    &seat.session,
                    None,
                    actions,
                    &loaded.settings,
                    &now.translation,
                    view_scripts::Screen {
                        // As `take` begins its pictures.
                        size: glam::Vec2::from(size.map(|pixels| pixels as f32)),
                        scale: 1.0,
                        fonts: fonts.clone(),
                    },
                );
                if let Some(known) = known {
                    now.view_scripts.run(known, time);
                    *heard = Some(seat.done);
                }
            }
            if debug_shapes::is_on(debug_shapes::SOUNDS) {
                for sound in seat.session.take_sounds() {
                    game_client::invisible::show_sound(&sound);
                }
                let (ongoing, areas) = (seat.session.ongoing(time), seat.session.sound_areas());
                game_client::invisible::show_ongoing(&ongoing, areas);
            }
            now.flights.follow(&seat.session, time);
            now.pieces
                .follow(&mut seat.session, time, |texture| scene.made_of(texture));
        })
    }
}

/// Takes the pictures while the game runs.
struct Photographer<'a> {
    loaded: &'a Loaded,
    renderer: Box<dyn Renderer>,
    ui: Ui,
    scene: Scene,
    lines: Option<Lines<'a>>,
    cameras: Cameras,
    shots: &'a [Wanted],
    /// By the number of the player.
    viewers: BTreeMap<usize, Viewer>,
    pictures: Vec<Option<(Vec<u8>, Taken)>>,
    /// How long textures have been scrolling when the game begins.
    time: Duration,
    /// Of the pictures, in pixels.
    size: [u32; 2],
    /// Those of the project, if a picture shows one.
    menus: BTreeMap<String, Menu>,
    /// The keys that menus show.
    controls: PlayerControls,
}

impl Watch for Photographer<'_> {
    fn ticked(&mut self, player: usize, seat: &mut Seat, now: Duration) {
        if let Some(viewer) = self.viewers.get_mut(&player) {
            viewer.follow(seat, now, self.loaded, &self.scene);
            let marks = seat.session.take_marks();
            let _ = self
                .scene
                .load_marks(self.renderer.as_mut(), &self.loaded.assets, &marks, now);
        }
    }

    fn between(&mut self, game: &Game, player: usize) -> Result<(), Error> {
        let at = At::Moves(player, game.seats[player].done);
        for i in 0..self.shots.len() {
            if self.shots[i].at == at {
                self.take(i, Some(game))?;
            }
        }
        Ok(())
    }
}

impl Photographer<'_> {
    fn take(&mut self, i: usize, game: Option<&Game>) -> Result<(), Error> {
        let Wanted { eyes, shot, .. } = &self.shots[i];
        if let (Some(menu), Some(game)) = (&shot.menu, game)
            && let Some(viewer) = self.viewers.get_mut(eyes)
        {
            let seat = &game.seats[*eyes];
            viewer.open_menu(seat, game.end_of_tick(), self.loaded, menu);
        }
        let Some(Viewer { now, board, .. }) = self.viewers.get_mut(eyes) else {
            return Ok(());
        };
        let renderer = self.renderer.as_mut();
        let seat = game.map(|game| &game.seats[*eyes]);
        if let (Some(game), Some(seat)) = (game, seat) {
            if !seat.is_playing() {
                let name = seat.name();
                let picture = format!("{}picture", self.shots[i].field);
                let picture = shot.output.as_ref().unwrap_or(&picture);
                return Err(Error::failed(format!(
                    "{name} is not in the game at the moment of {picture}"
                )));
            }
            now.follow(seat, game.end_of_tick());
            now.time = self.time + game.time();
            let assets = &self.loaded.assets;
            for figures in [now.figure.as_slice(), &now.others] {
                let loaded = self.scene.load_items(renderer, assets, figures);
                loaded.map_err(Error::failed)?;
            }
            self.scene
                .load_flights(renderer, assets, &now.flights)
                .map_err(Error::failed)?;
            self.scene
                .load_view_sprites(renderer, assets, now.view_scripts.sprites())
                .map_err(Error::failed)?;
            if let Some(lines) = &mut self.lines {
                let all = board.shapes().map(|(_, shape)| shape);
                lines.shapes = all.chain(seat.session.shapes()).cloned().collect();
            }
        }
        self.scene.set_time(now.time);
        self.scene
            .set_light(renderer, &now.lamps, &now.movers)
            .map_err(Error::failed)?;
        let camera = shot.camera.as_ref();
        let camera = camera.and_then(|name| self.cameras.get(name));
        let physics = seat.and_then(|seat| seat.session.physics());
        let placement = camera.zip(physics).map(|(camera, physics)| {
            let player = now.player(shot);
            (camera.create)().place(&player, physics, 0.0)
        });
        let ground = seat.and_then(|seat| seat.session.map_ground(now.clock));
        let mut screens = shot.menu.as_deref().and_then(ShortName::new).map(|name| {
            let menus = self.menus.clone();
            let mut screens = Screens::new(Box::new(move || menus.clone()));
            screens.handle(&Request::Open(name));
            screens
        });
        let menu = screens.as_mut().map(|screens| Over {
            screens,
            assets: &self.loaded.assets,
            settings: &self.loaded.settings,
            controls: &self.controls,
        });
        self.pictures[i] = Some(take(
            renderer,
            (&mut self.ui, menu),
            (
                &mut self.scene,
                ground.as_ref().map(|ground| ground as &dyn Ground),
            ),
            self.lines.as_mut(),
            now,
            (shot, self.size),
            placement,
        )?);
        Ok(())
    }
}

/// A menu that is open over the game, and what it shows of the program.
struct Over<'a> {
    screens: &'a mut Screens,
    assets: &'a Assets,
    settings: &'a Settings,
    controls: &'a PlayerControls,
}

impl Over<'_> {
    fn draw(
        &mut self,
        renderer: &mut dyn Renderer,
        ui: &mut Ui,
        screen: Rect,
        now: &Now,
    ) -> Result<(), Error> {
        let known = Known {
            state: State {
                is_playing: true,
                is_alone: now.players.len() < 2,
            },
            loading: 1.0,
            settings: self.settings,
            controls: self.controls,
            translation: &now.translation,
            players: &now.players,
            heard: Heard {
                texts: &now.heard,
                forgotten: now.forgotten,
                muted: &[],
                now: now.clock,
            },
        };
        let drawn = (self.screens).draw(ui, screen, renderer, self.assets, known, now.clock);
        drawn.map(|_| ()).map_err(Error::failed)
    }
}

/// With the fonts of the project.
pub fn ui_of(assets: &Assets) -> Ui {
    let mut ui = Ui::new();
    Fonts::new(assets).refresh(&mut ui);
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
    /// Other players, and bodies that were left behind.
    others: Vec<Figure>,
    hands: Hands,
    /// Of what broke.
    pieces: Pieces,
    flights: Shown,
    effects: Effects,
    texts: Vec<(ScreenPlace, ScreenText)>,
    /// Who is in the game, and what they wrote, for menus.
    players: Arc<Vec<ListedPlayer>>,
    heard: Arc<Vec<HeardText>>,
    /// How many texts came before those and are gone.
    forgotten: u64,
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
            players: Arc::default(),
            heard: Arc::default(),
            forgotten: 0,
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

    fn follow(&mut self, seat: &Seat, now: Duration) {
        self.clock = now;
        self.eye = seat.session.eye(now).unwrap_or(self.eye);
        self.yaw = seat.command.yaw;
        let camera = seat.session.controlled_camera(now);
        self.elsewhere = camera.map(|position| Placement {
            position,
            yaw: seat.command.yaw,
            pitch: seat.command.pitch,
            shows_player: true,
        });
        self.movers = seat.session.shown_movers(now);
        self.lamps = seat.session.lamps();
        self.strengths = seat.session.strengths();
        self.lights = (seat.session).lights(now, [seat.command.yaw, seat.command.pitch]);
        self.usable = seat.session.usable().map(|_| seat.command.use_key);
        self.texts = seat.session.texts().to_vec();
        self.players = seat.session.players();
        self.heard = seat.session.heard();
        self.forgotten = seat.session.forgotten_texts();
        self.figure = seat.session.own_figure(now, self.yaw, seat.command.pitch);
        self.others = seat.session.figures(now);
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
    (ui, mut menu): (&mut Ui, Option<Over>),
    (scene, ground): (&mut Scene, Option<&dyn Ground>),
    mut lines: Option<&mut Lines>,
    now: &Now,
    (shot, size): (&Shot, [u32; 2]),
    placement: Option<Placement>,
) -> Result<(Vec<u8>, Taken), Error> {
    let [width, height] = size.map(|pixels| pixels as f32);
    if let Some(menu) = &mut menu {
        for _ in 0..MENU_FRAMES {
            let screen = ui.begin(size, 1.0);
            menu.draw(renderer, ui, screen, now)?;
            ui.finish(renderer).map_err(Error::failed)?;
            menu.screens.end_frame(ui);
        }
    }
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
    let screen = ui.begin(size, 1.0);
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
    if let Some(menu) = &mut menu {
        menu.draw(renderer, ui, screen, now)?;
    }
    let view = View::new(&camera, width / height).with_rows(height);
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
        draws.extend(wireframe.draws(&camera, height, width / height, shapes.iter()));
        wireframe::labels(ui, screen, &camera, shapes.iter());
    }
    let overlay = ui.finish(renderer).map_err(Error::failed)?;
    let sprites = scene.sprites(Some(&view), now.view_scripts.sprites());
    let frame = Frame {
        camera,
        area: None,
        clear: [0.0; 3],
        sky: scene.sky,
        fog: scene.fog(camera.position),
        draws: &draws,
        sprites: &sprites,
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
