// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays a map without a window, for the commands `run-game` and `screenshot`.

use crate::begins::Begin;
use crate::command_line::wrong;
use crate::entity_places::{EntityPlace, places};
use crate::events::{Chosen, Event, Events, Watcher};
use crate::maps::{Loaded, load, rounded};
use crate::plans::{Awaited, MAX_PLAYERS, Plan, PlannedMove, check_plans};
use crate::shown_texts::{Screens, ShownText};
use crate::use_key::UsedKey;
use commands::{Context, Error};
use controls::Controls;
use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec2, Vec3, Vec3Swizzles};
use hitboxes::Body;
use net_api::LocalNetwork;
use physics_api::{Command, Physics, PlayerState};
use project::Warning;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use world::{EntityId, PlayerId, PlayerName, World};

pub const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

/// Of the random numbers in a game with several players, so that the same input always gives
/// the same result.
const SEED: u64 = 1;

#[derive(Deserialize, JsonSchema)]
pub struct RunGame {
    #[serde(flatten)]
    alone: Alone,
    /// Several players in the same game, instead of `start` and `moves`. Each has moves of
    /// their own, and everyone plays at the same time.
    #[serde(default)]
    #[schemars(length(max = MAX_PLAYERS))]
    players: Vec<Plan>,
    /// Which of the events come back. The first 100 unless given.
    #[serde(default)]
    events: Chosen,
    /// Names of entities whose places at the end of the game are wanted, in `places`.
    #[serde(default)]
    #[schemars(length(max = 32))]
    places_of: Vec<String>,
}

/// A game with one player.
#[derive(Deserialize, JsonSchema)]
pub struct Alone {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    pub folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    pub map: Option<String>,
    /// Where to start instead of a player start, such as to test one part of the map.
    #[serde(default)]
    pub start: Option<Place>,
    /// What the player does, in this order. Stands still for 3 seconds unless
    /// given.
    #[serde(default)]
    #[schemars(length(min = 1, max = 100))]
    pub moves: Option<Vec<Move>>,
}

/// Where to start. If a player has no room there, they appear at a player start.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Place {
    /// Where the eyes are, in metres, as for a screenshot. Closer to the floor, the
    /// player stands on it.
    pub position: [f32; 3],
    /// Direction in degrees, as in maps.
    #[serde(default)]
    #[schemars(range(min = -360.0, max = 360.0))]
    pub facing: f32,
    /// How far up the player looks, in degrees.
    #[serde(default)]
    #[schemars(range(min = -89.0, max = 89.0))]
    pub pitch: f32,
}

impl From<Place> for game_start::Place {
    fn from(place: Place) -> Self {
        Self {
            eye: Vec3::from(place.position),
            yaw: place.facing.to_radians(),
            pitch: place.pitch.to_radians(),
        }
    }
}

pub fn stand_still() -> Vec<Move> {
    vec![Move {
        seconds: Some(3.0),
        to: None,
        forward: 0.0,
        side: 0.0,
        facing: None,
        pitch: None,
        jump: false,
        duck: false,
        use_key: false,
        actions: Vec::new(),
    }]
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Move {
    /// How long. With `to`, the longest time that it may take, which is 10 unless given.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 60.0))]
    pub seconds: Option<f32>,
    /// Walks straight to this place, x and y in metres, instead of `forward` and `side`.
    /// The move ends when the player stands there, or something was in the way for too long.
    #[serde(default)]
    #[schemars(inner(range(min = -1000.0, max = 1000.0)))]
    pub to: Option<[f32; 2]>,
    /// From -1, full speed backwards, to 1.
    #[serde(default)]
    #[schemars(range(min = -1.0, max = 1.0))]
    pub forward: f32,
    /// From -1, full speed to the left, to 1.
    #[serde(default)]
    #[schemars(range(min = -1.0, max = 1.0))]
    pub side: f32,
    /// Direction in degrees, as in maps. As before unless given, and at first
    /// as the spawn faces.
    #[serde(default)]
    #[schemars(range(min = -360.0, max = 360.0))]
    pub facing: Option<f32>,
    /// How far up the player looks, in degrees. As before unless given.
    #[serde(default)]
    #[schemars(range(min = -89.0, max = 89.0))]
    pub pitch: Option<f32>,
    /// Holds the key to jump.
    #[serde(default)]
    pub jump: bool,
    /// Holds the key to duck.
    #[serde(default)]
    pub duck: bool,
    /// Holds the key to use what the player looks at.
    #[serde(default, rename = "use")]
    pub use_key: bool,
    /// Holds the keys of these actions that only the game knows, by their names in its
    /// controls.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pub actions: Vec<String>,
}

/// How long a move to a place may take unless it says so, in seconds, or one that waits.
const LONGEST: f32 = 10.0;
/// How close to a place the player has to stand, in metres.
const NEAR: f32 = 0.1;
/// Slower than this, in metres per second, the player stands.
const STANDS: f32 = 0.1;
/// From this distance on, in metres, the player takes smaller steps.
const SMALL_STEPS: f32 = 0.2;

impl Move {
    /// How many ticks it takes at most.
    pub fn ticks(&self) -> u32 {
        (self.seconds.unwrap_or(LONGEST) * TICKS_PER_SECOND as f32).round() as u32
    }

    /// How much of the full speed to walk with now, forward and to the right.
    pub fn walk(&self, session: &Session, yaw: f32) -> [f32; 2] {
        let Some(to) = self.to else {
            return [self.forward, self.side];
        };
        let (Some(physics), Some(player)) = (session.physics(), session.player()) else {
            return [0.0; 2];
        };
        let way = Vec2::from(to) - self.stops_at(physics, *player, yaw);
        let push = (way / SMALL_STEPS).clamp_length_max(1.0);
        let ahead = Vec2::from_angle(yaw);
        [push.dot(ahead), -push.dot(ahead.perp())]
    }

    /// Where the player slides to without another step. Walking from there to the place
    /// also brakes in time, whatever the physics is.
    fn stops_at(&self, physics: &dyn Physics, mut player: PlayerState, yaw: f32) -> Vec2 {
        let still = Command {
            yaw,
            jump: self.jump,
            duck: self.duck,
            ..Default::default()
        };
        // Long enough for a jump.
        for _ in 0..TICKS_PER_SECOND {
            let before = player.velocity.length();
            physics.move_player(&mut player, &still, &[], TICK.as_secs_f32());
            if player.on_ground && player.velocity.length() >= before {
                break;
            }
        }
        player.position.xy()
    }

    /// Whether the player stands or swims at the place to go to. `None` without one.
    pub fn has_arrived(&self, session: &Session) -> Option<bool> {
        let to = Vec2::from(self.to?);
        let is_there = session.player().is_some_and(|player| {
            let wet = session.physics().and_then(|physics| physics.wet(player));
            (player.on_ground || wet.is_some_and(|wet| wet.swims))
                && player.velocity.xy().length() < STANDS
                && player.position.xy().distance(to) < NEAR
        });
        Some(is_there)
    }
}

#[derive(Serialize, JsonSchema)]
pub struct Played {
    /// The map that was played.
    map: String,
    #[serde(flatten)]
    alone: Option<PlayedAlone>,
    #[serde(flatten)]
    together: Option<PlayedTogether>,
    /// What entities did, in the order of time. The first 100, unless `events` in the input
    /// chooses others.
    events: Vec<Event>,
    /// How many events there were, also those that the input did not ask for.
    event_count: usize,
    /// How many events the input asked for that are not listed.
    events_left_out: usize,
    /// What the server wrote on the screen of a player, in the order of time: the first 50.
    /// Each is listed when it arrives or changes.
    texts: Vec<ShownText>,
    /// How many more texts there were.
    #[serde(skip_serializing_if = "is_zero")]
    texts_left_out: usize,
    /// Where the entities of `places_of` were at the end.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    places: Vec<EntityPlace>,
    /// What the game left out, such as a script with a mistake, and players who did not
    /// begin where `start` said.
    warnings: Vec<Warning>,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

#[derive(Serialize, JsonSchema)]
struct PlayedAlone {
    /// Where the player appeared. Only with one player.
    start: Standing,
    /// Where the player was after each move. Only with one player.
    after: Vec<Standing>,
}

#[derive(Serialize, JsonSchema)]
struct PlayedTogether {
    /// What became of each player, in the order of the input. Only with several players.
    players: Vec<PlayedOne>,
    /// Moves that didn't get to their place, or waited for something that didn't happen in
    /// time. Empty if everything went as planned. Only with several players.
    missed: Vec<Missed>,
}

#[derive(Serialize, JsonSchema)]
struct PlayedOne {
    /// The name of the player.
    name: String,
    /// When the player appeared, in seconds after the first move of the game began.
    joined: f64,
    /// Where that was.
    start: Standing,
    /// How it was after each move.
    after: Vec<After>,
    /// When the player left, if they did.
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<f64>,
}

/// A move of one of several players.
#[derive(Serialize, JsonSchema)]
struct After {
    /// When the move ended, in seconds after the first move of the game began.
    seconds: f64,
    #[serde(flatten)]
    standing: Standing,
    /// Whether what the move waited for was so. Missing for moves without `until`.
    #[serde(skip_serializing_if = "Option::is_none")]
    happened: Option<bool>,
    /// The item that the player holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<String>,
    /// The entity that the player carries, by its name, or its type if it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    carries: Option<String>,
    /// The entity that the player controls, in the same way.
    #[serde(skip_serializing_if = "Option::is_none")]
    controls: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Missed {
    /// Whose move it was.
    player: String,
    /// Which one, counted from 0 as in `after`.
    #[serde(rename = "move")]
    number: usize,
    /// What was missing.
    message: String,
}

#[derive(Serialize, JsonSchema)]
struct Standing {
    /// The middle of the feet, in metres.
    position: [f64; 3],
    /// Whether the player stands on something.
    on_ground: bool,
    /// What that is made of, if its material says so. Sounds and effects will
    /// depend on it.
    surface: Option<String>,
    /// Whether the player got to the place in `to`. Missing for other moves.
    #[serde(skip_serializing_if = "Option::is_none")]
    reached: Option<bool>,
    /// What the use key reached when the move pressed it. Missing for moves without `use`.
    #[serde(skip_serializing_if = "Option::is_none")]
    used: Option<UsedKey>,
}

pub fn run_game(context: &Context, input: RunGame) -> Result<Played, Error> {
    let Alone {
        folder,
        map,
        start,
        moves,
    } = input.alone;
    let mut loaded = load(context, folder.clone(), map)?;
    let plans = match input.players.is_empty() {
        true => {
            let moves = moves.unwrap_or_else(stand_still);
            check_moves(&moves, &loaded.controls)?;
            vec![Plan::alone(start, moves)]
        }
        false => {
            check_together(start.is_some(), moves.is_some(), &input.players, &loaded)?;
            input.players
        }
    };
    let mut game = Game::start(&mut loaded, plans, &[], input.events)?;
    let mut notes = Notes {
        loaded: &loaded,
        players: Vec::new(),
        began: Duration::ZERO,
        screens: Screens::new(game.seats.len()),
        begins: Vec::new(),
    };
    notes.players.resize_with(game.seats.len(), Vec::new);
    notes.begins.resize_with(game.seats.len(), || None);
    game.run(&mut notes)?;
    let Notes {
        players,
        screens,
        begins,
        ..
    } = notes;
    let moved = game.seats.iter().zip(&begins).filter_map(|(seat, begin)| {
        let begin = begin.as_ref()?;
        begin.warning(seat.name(), &loaded.file)
    });
    let mut warnings = warnings(loaded.mistakes, folder.as_deref());
    warnings.extend(moved);
    let (mut alone, mut together) = (None, None);
    let mut each = game.seats.iter().zip(players).map(|(seat, mut notes)| {
        let first = notes.remove(0);
        let left = seat.left;
        (seat.name(), first, notes, left)
    });
    if game.is_alone() {
        alone = each.next().map(|(_, first, after, _)| PlayedAlone {
            start: first.standing,
            after: after.into_iter().map(|after| after.standing).collect(),
        });
    } else {
        let players = each.map(|(name, first, after, left)| PlayedOne {
            name: name.into(),
            joined: first.seconds,
            start: first.standing,
            after,
            left,
        });
        together = Some(PlayedTogether {
            players: players.collect(),
            missed: std::mem::take(&mut game.missed),
        });
    }
    let world = game.server.world();
    let places = places(world, &input.places_of);
    let Events {
        listed,
        count,
        left_out,
    } = game.watcher.finish(world);
    Ok(Played {
        alone,
        together,
        events: listed,
        event_count: count,
        events_left_out: left_out,
        texts: screens.shown,
        texts_left_out: screens.left_out,
        places,
        warnings,
        map: loaded.file,
    })
}

/// Writes down how the players are between their moves.
struct Notes<'a> {
    loaded: &'a Loaded,
    /// The first one of each player is from when they appeared.
    players: Vec<Vec<After>>,
    /// When the first move began.
    began: Duration,
    screens: Screens,
    /// How those began who have a `start`, once they have appeared.
    begins: Vec<Option<Begin>>,
}

impl Watch for Notes<'_> {
    fn ticked(&mut self, player: usize, seat: &mut Seat, now: Duration) {
        let time = now.saturating_sub(self.began);
        if let Some(begin) = &mut self.begins[player]
            && begin.fell
            && begin.landed.is_none()
            && seat.player.on_ground
        {
            let seconds = (time.as_secs_f64() * 100.0).round() / 100.0;
            begin.landed = Some((seat.player.position, seconds));
        }
        let name = seat.plan.name.clone();
        self.screens.look(player, &name, &mut seat.session, time);
    }

    fn between(&mut self, game: &Game, player: usize) -> Result<(), Error> {
        let seat = &game.seats[player];
        self.began = game.began.unwrap_or_default();
        if self.players[player].is_empty()
            && let Some((eye, has_room)) = seat.start
        {
            let physics = seat.session.physics();
            let wet = physics.and_then(|physics| physics.wet(&seat.player));
            self.begins[player] = Some(Begin {
                feet: Some(seat.player.position),
                fell: !seat.player.on_ground && !wet.is_some_and(|wet| wet.swims),
                ..Begin::new(eye, has_room)
            });
        }
        let Loaded { map, assets, .. } = self.loaded;
        let surface = seat.session.ground().and_then(|ground| {
            let material = content::material(assets, map.textures.get(ground)?);
            material.get().surface.clone()
        });
        let world = game.server.world();
        let id = id_of(world, seat.name());
        let held = id.and_then(|id| world.held(id));
        let mut entities = world.ids();
        let is_carried = |entity: &EntityId| {
            let body = world.body(*entity);
            id.is_some() && body.is_ok_and(|body| body.carried_by == id)
        };
        let controlled = id.and_then(|id| world.controlled(id));
        self.players[player].push(After {
            seconds: game.seconds(),
            standing: Standing {
                position: rounded(seat.player.position),
                on_ground: seat.player.on_ground,
                surface,
                reached: seat.outcome.reached,
                used: seat.outcome.used.clone(),
            },
            happened: seat.outcome.happened,
            item: held.map(|item| item.name().into()),
            carries: entities.find(is_carried).map(|id| called(world, id)),
            controls: controlled.map(|control| called(world, control.entity)),
        });
        Ok(())
    }
}

/// The name of an entity, or its type if it has none.
pub fn called(world: &World, id: EntityId) -> String {
    let name = world.name(id).ok().filter(|name| !name.is_empty());
    let type_name = || world.type_of(id).map_or("", |known| known.name());
    name.unwrap_or_else(type_name).into()
}

/// Whoever plays with this name. Without one, the only player.
fn id_of(world: &World, name: &str) -> Option<PlayerId> {
    let mut players = world.players().iter().map(|player| player.id);
    if name.is_empty() {
        return players.next();
    }
    players.find(|id| {
        let listed = world.listed(*id);
        listed.is_some_and(|listed| listed.name.as_str() == name)
    })
}

/// With the names of files from the folder around the project.
pub fn warnings(mistakes: Vec<project::Error>, folder: Option<&str>) -> Vec<Warning> {
    let warnings = mistakes.into_iter().map(|error| match folder {
        Some(folder) => error.inside(folder).into(),
        None => error.into(),
    });
    warnings.collect()
}

/// The input for several players, which doesn't go together with that for one.
pub fn check_together(
    has_start: bool,
    has_moves: bool,
    plans: &[Plan],
    loaded: &Loaded,
) -> Result<(), Error> {
    for (field, is_given) in [("start", has_start), ("moves", has_moves)] {
        if is_given {
            let expected = "nothing, because each of the players has their own";
            return Err(wrong(field, expected, "a value"));
        }
    }
    check_plans(plans, &loaded.controls)
}

pub fn check_moves(moves: &[Move], controls: &Controls) -> Result<(), Error> {
    for (i, held) in moves.iter().enumerate() {
        check_move(&format!("moves[{i}]"), held, false, controls)?;
    }
    Ok(())
}

/// What no schema says: which inputs of a move go together, and that the game's own actions
/// have to exist.
pub fn check_move(field: &str, held: &Move, waits: bool, controls: &Controls) -> Result<(), Error> {
    let own: Vec<&str> = controls.own().map(|name| &**name).collect();
    if held.to.is_some() && [held.forward, held.side] != [0.0; 2] {
        let expected = "without forward and side, because the player walks there";
        return Err(wrong(&format!("{field}.to"), expected, "with them"));
    }
    if held.to.is_some() && waits {
        let expected = "a move of its own, before or after the one with until";
        return Err(wrong(&format!("{field}.to"), expected, "both in one"));
    }
    if held.to.is_none() && held.seconds.is_none() && !waits {
        let expected = "a number from 0 to 60, unless the move has a to";
        return Err(wrong(&format!("{field}.seconds"), expected, "nothing"));
    }
    if let Some(name) = held.actions.iter().find(|name| !own.contains(&&***name)) {
        let expected = match own.is_empty() {
            true => "nothing, because the game has no actions of its own".into(),
            false => own.join(" or "),
        };
        return Err(wrong(&format!("{field}.actions"), &expected, name));
    }
    Ok(())
}

/// Follows a game while it runs.
pub trait Watch {
    /// After each tick of each player who plays.
    fn ticked(&mut self, _player: usize, _seat: &mut Seat, _now: Duration) {}
    /// When a player has appeared, and then after each of their moves, before the next one
    /// begins.
    fn between(&mut self, _game: &Game, _player: usize) -> Result<(), Error> {
        Ok(())
    }
}

impl Watch for () {}

/// Players on a server of their own, in the same program.
pub struct Game {
    server: Server,
    watcher: Watcher,
    pub seats: Vec<Seat>,
    pub now: Duration,
    /// When the first move began.
    began: Option<Duration>,
    missed: Vec<Missed>,
}

/// One player, and how far they are.
pub struct Seat {
    plan: Plan,
    pub session: Session,
    pub player: PlayerState,
    /// What the player did last.
    pub command: Command,
    state: State,
    /// How many moves are over.
    pub done: usize,
    /// The move that the player is at.
    current: Option<Current>,
    /// Of the move before.
    outcome: Outcome,
    /// Where `start` puts the eyes, and whether a player has room there.
    start: Option<([f32; 3], bool)>,
    /// When they left, in seconds since the first move of the game.
    left: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// Has not appeared yet.
    Coming,
    Playing,
    Left,
}

struct Current {
    /// The tick of the server before it.
    began: u32,
    ticks_left: u32,
}

#[derive(Default)]
struct Outcome {
    reached: Option<bool>,
    happened: Option<bool>,
    /// What the use key reached, if the move held it.
    used: Option<UsedKey>,
}

/// How long to wait for the first shapes from the server.
const TICKS_FOR_SHAPES: u32 = TICKS_PER_SECOND / 2;

impl Game {
    /// Returns as soon as everyone has appeared who is there from the start. With debugging
    /// views to show, it also waits for the shapes of the server, which takes some ticks.
    pub fn start(
        loaded: &mut Loaded,
        plans: Vec<Plan>,
        views: &[String],
        events: Chosen,
    ) -> Result<Self, Error> {
        let LocalNetwork(network) = loaded.registry.take().map_err(Error::failed)?;
        let any = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let open = || network.open(any).map_err(Error::failed);

        let transport = open()?;
        let address = transport.address().map_err(Error::failed)?;
        let config = game_server::Config {
            map: &loaded.map,
            map_name: loaded.name.clone(),
            map_checksum: loaded.checksum,
            max_players: plans.len(),
            entity_types: std::mem::take(&mut loaded.entity_types),
        };
        let mut server = Server::new(transport, loaded.physics, config).map_err(Error::failed)?;
        let mut watcher = Watcher::new(server.world(), &loaded.map, events);
        let body = Arc::new(Body::load(&loaded.assets));
        server.set_player_body(Arc::clone(&body));
        if let Ok(rigid) = loaded.registry.take() {
            server.let_fall(rigid, &loaded.map);
        }
        let [for_server, for_client] = std::mem::take(&mut loaded.item_scripts);
        server.set_item_scripts(for_server);
        server.set_actions(loaded.controls.own().map(|name| name.to_string()));
        // Otherwise it sends no shapes.
        server.allow_cheats(!views.is_empty());

        let mut for_client = Some(for_client);
        let mut seats = Vec::new();
        for mut plan in plans {
            let (map, checksum) = (loaded.map.clone(), loaded.checksum);
            let load_map = move |_: &str| Ok((map.clone(), checksum));
            let session = Session::new(open()?, address, loaded.physics, Box::new(load_map));
            let mut session = session.map_err(Error::failed)?;
            session.set_animations(Arc::clone(body.animations()));
            session.set_body(&body);
            let scripts = for_client.take();
            session.set_item_scripts(scripts.unwrap_or_else(|| loaded.more_item_scripts()));
            session.show_shapes(views.iter().cloned());
            let name = PlayerName::new(&plan.name);
            session.set_name(name.clone());
            let place = plan.start.take().map(game_start::Place::from);
            let start = place.map(|place| {
                let game_start::Place { eye, yaw, pitch } = place;
                let has_room = match name {
                    Some(name) => server.start_named(name, eye, yaw, pitch),
                    None => server.start_first(eye, yaw, pitch),
                };
                (eye.to_array(), has_room)
            });
            if !plan.is_alone() {
                server.seed_random(SEED);
                watcher.name_players();
            }
            if plan.joins_after().is_some() {
                session.set_faults(plan.faults());
            }
            for until in plan.moves.iter().filter_map(|held| held.until.as_ref()) {
                if let Some(Awaited::Event { entity, what, .. }) = until.awaited() {
                    watcher.wait_for(entity, what);
                }
            }
            seats.push(Seat {
                plan,
                session,
                player: PlayerState::at(Vec3::ZERO),
                command: Command::default(),
                state: State::Coming,
                done: 0,
                current: None,
                outcome: Outcome::default(),
                start,
                left: None,
            });
        }
        let mut game = Self {
            server,
            watcher,
            seats,
            now: Duration::ZERO,
            began: None,
            missed: Vec::new(),
        };
        // Fails by itself if the server does not answer.
        while !game.first_seats().all(|seat| seat.state == State::Playing) {
            game.step(&mut ())?;
        }
        game.watcher.start(game.server.world());
        if !views.is_empty() {
            for _ in 0..TICKS_FOR_SHAPES {
                if game.first_seats().all(|seat| seat.session.has_shapes()) {
                    break;
                }
                game.step(&mut ())?;
            }
        }
        for seat in &mut game.seats {
            seat.session.set_faults(seat.plan.faults());
        }
        Ok(game)
    }

    /// Of those who are there before the first move.
    fn first_seats(&self) -> impl Iterator<Item = &Seat> {
        let mut seats = self.seats.iter();
        std::iter::from_fn(move || seats.find(|seat| seat.plan.joins_after().is_none()))
    }

    fn is_alone(&self) -> bool {
        self.seats.iter().any(|seat| seat.plan.is_alone())
    }

    /// Since the first move began.
    pub fn time(&self) -> Duration {
        self.began.map_or(Duration::ZERO, |began| self.now - began)
    }

    fn seconds(&self) -> f64 {
        (self.time().as_secs_f64() * 100.0).round() / 100.0
    }

    /// Lets everyone do all their moves.
    pub fn run(&mut self, watch: &mut impl Watch) -> Result<(), Error> {
        self.began = Some(self.now);
        for i in 0..self.seats.len() {
            if self.seats[i].state == State::Playing {
                watch.between(self, i)?;
            }
        }
        loop {
            for i in 0..self.seats.len() {
                self.begin_move(i, watch)?;
            }
            if self.seats.iter().all(Seat::is_done) {
                return Ok(());
            }
            for i in self.step(watch)? {
                watch.between(self, i)?;
            }
            self.end_moves(watch)?;
        }
    }

    /// Those that are over after this tick, whatever the order of the players is.
    fn end_moves(&mut self, watch: &mut impl Watch) -> Result<(), Error> {
        // One that ends can be what another one waits for.
        let mut has_ended = true;
        while has_ended {
            has_ended = false;
            for i in 0..self.seats.len() {
                let Some(current) = &self.seats[i].current else {
                    continue;
                };
                let outcome = self.outcome(i);
                let is_late = current.ticks_left == 0;
                let Outcome {
                    reached, happened, ..
                } = outcome;
                if reached == Some(true) || happened.unwrap_or(is_late) {
                    self.end_move(i, self.ended(i), watch)?;
                    has_ended = true;
                }
            }
        }
        // All that is left waits in vain.
        let is_late = |i: &usize| {
            let current = self.seats[*i].current.as_ref();
            current.is_some_and(|current| current.ticks_left == 0)
        };
        let late = (0..self.seats.len()).filter(is_late);
        let late: Vec<_> = late.map(|i| (i, self.ended(i))).collect();
        for (i, ended) in late {
            self.end_move(i, ended, watch)?;
        }
        Ok(())
    }

    /// The next move of a player who has finished the one before, if there is one.
    fn begin_move(&mut self, i: usize, watch: &mut impl Watch) -> Result<(), Error> {
        let began = self.server.world().tick();
        while self.seats[i].begin(began) {
            let current = self.seats[i].current.as_ref();
            if current.is_some_and(|current| current.ticks_left > 0) {
                return Ok(());
            }
            self.end_move(i, self.ended(i), watch)?;
        }
        let seconds = self.seconds();
        let seat = &mut self.seats[i];
        if seat.is_done() && seat.state == State::Playing && seat.plan.leaves {
            seat.session.leave();
            seat.state = State::Left;
            seat.left = Some(seconds);
        }
        Ok(())
    }

    /// What becomes of a move that ends now, and why it missed its aim, if it did.
    fn ended(&self, i: usize) -> (Outcome, Option<String>) {
        let outcome = self.outcome(i);
        let has_missed = [outcome.reached, outcome.happened].contains(&Some(false));
        let why = (has_missed && !self.is_alone()).then(|| self.why_missed(i));
        (outcome, why)
    }

    fn end_move(
        &mut self,
        i: usize,
        (outcome, why): (Outcome, Option<String>),
        watch: &mut impl Watch,
    ) -> Result<(), Error> {
        if let Some(message) = why {
            self.missed.push(Missed {
                player: self.seats[i].name().into(),
                number: self.seats[i].done,
                message,
            });
        }
        let used = self.used(i);
        let seat = &mut self.seats[i];
        seat.outcome = Outcome { used, ..outcome };
        seat.current = None;
        seat.done += 1;
        watch.between(self, i)
    }

    /// What the use key reached in the move that ends now, if it held the key.
    fn used(&mut self, i: usize) -> Option<UsedKey> {
        let seat = &self.seats[i];
        let id = id_of(self.server.world(), seat.name())?;
        // Also after other moves, so that a press never counts for a later one.
        let used = self.server.take_used(id);
        let holds = |number: usize| {
            let planned = seat.plan.moves.get(number);
            planned.is_some_and(|planned| planned.held.use_key)
        };
        let was_held = seat.done.checked_sub(1).is_some_and(holds);
        holds(seat.done).then(|| UsedKey::new(self.server.world(), used, was_held))
    }

    /// Of the move that the player is at, if it ended now.
    fn outcome(&self, i: usize) -> Outcome {
        let seat = &self.seats[i];
        let Some(PlannedMove { held, until }) = seat.planned() else {
            return Outcome::default();
        };
        let awaited = until.as_ref().and_then(|until| until.awaited());
        Outcome {
            used: None,
            reached: held.has_arrived(&seat.session),
            happened: awaited.map(|awaited| match awaited {
                Awaited::Event {
                    entity,
                    what,
                    from_now,
                } => {
                    let began = seat.current.as_ref().map(|current| current.began);
                    let last = self.watcher.last(entity, what);
                    last.is_some_and(|last| !from_now || Some(last) > began)
                }
                Awaited::Place { player, at, within } => {
                    let far = self.distance(player, at);
                    far.is_some_and(|far| far <= within)
                }
                Awaited::Moves { player, count } => self.seats.iter().any(|seat| {
                    seat.name() == player && seat.state != State::Coming && seat.done >= count
                }),
            }),
        }
    }

    /// Of a player from a place. Its height only counts if it has one. `None` if they are not
    /// in the game.
    fn distance(&self, player: &str, at: &[f32]) -> Option<f32> {
        let feet = self.feet(player)?.to_array();
        let squares = feet.iter().zip(at).map(|(a, b)| (a - b).powi(2));
        Some(squares.sum::<f32>().sqrt())
    }

    /// Where the server has a player.
    fn feet(&self, player: &str) -> Option<Vec3> {
        let world = self.server.world();
        let player = world.player(id_of(world, player)?)?;
        Some(player.state.position)
    }

    /// For people, about the move that the player is at.
    fn why_missed(&self, i: usize) -> String {
        let seat = &self.seats[i];
        let Some(PlannedMove { held, until }) = seat.planned() else {
            return String::new();
        };
        let round = |n: f32| (n * 100.0).round() / 100.0;
        let place = |place: &[f32]| {
            let numbers = place.iter().map(|n| round(*n).to_string());
            numbers.collect::<Vec<_>>().join(" ")
        };
        let after = format!("after {} seconds", held.seconds.unwrap_or(LONGEST));
        if let Some(to) = held.to {
            let at = seat.player.position.xy();
            let far = round(at.distance(to.into()));
            let (at, to) = (place(&at.to_array()), place(&to));
            return format!("was at {at} {after}, {far} m from {to}");
        }
        match until.as_ref().and_then(|until| until.awaited()) {
            Some(Awaited::Event {
                entity,
                what,
                from_now,
            }) => {
                let since = if from_now {
                    ", since the move began"
                } else {
                    ""
                };
                let mut message = format!("{entity} had not {} {after}{since}", what.done());
                if self.server.world().find(entity).next().is_none() {
                    message += ". Nothing has this name now";
                }
                message
            }
            Some(Awaited::Place { player, at, .. }) => {
                let feet = self.feet(player).zip(self.distance(player, at));
                match feet {
                    Some((feet, far)) => {
                        let (feet, at, far) = (place(&feet.to_array()), place(at), round(far));
                        format!("{player} was at {feet} {after}, {far} m from {at}")
                    }
                    None => format!("{player} was not in the game {after}"),
                }
            }
            Some(Awaited::Moves { player, count }) => {
                let other = self.seats.iter().find(|seat| seat.name() == player);
                match other.filter(|other| other.state != State::Coming) {
                    Some(other) => {
                        let done = other.done;
                        format!("{player} had finished {done} moves {after}, not {count}")
                    }
                    None => format!("{player} had not joined {after}"),
                }
            }
            None => String::new(),
        }
    }

    /// One tick for everyone. Returns who has appeared in it.
    fn step(&mut self, watch: &mut impl Watch) -> Result<Vec<usize>, Error> {
        self.now += TICK;
        self.server.update(self.now);
        self.watcher.look(self.server.world());
        for ask in self.server.take_asks() {
            tracing::info!(?ask, "not done, because this game only runs for a moment");
        }
        let mut came = Vec::new();
        for (i, seat) in self.seats.iter_mut().enumerate() {
            let is_due = seat.plan.joins_after().is_none_or(|after| {
                let time = self.began.map(|began| self.now - began);
                time.is_some_and(|time| time > after)
            });
            match seat.state {
                State::Coming if is_due => {
                    if seat.join(self.now)? {
                        came.push(i);
                    }
                }
                State::Playing => {
                    seat.update(self.now)?;
                    watch.ticked(i, seat, self.now);
                }
                State::Coming | State::Left => {}
            }
        }
        Ok(came)
    }

    /// The moment to ask the sessions about, so that everything is where the last
    /// tick put it. The picture on a screen is always on its way there.
    pub fn end_of_tick(&self) -> Duration {
        self.now + TICK
    }
}

impl Seat {
    /// Empty for the only player of a game.
    pub fn name(&self) -> &str {
        &self.plan.name
    }

    pub fn is_playing(&self) -> bool {
        self.state == State::Playing
    }

    fn is_done(&self) -> bool {
        match self.state {
            State::Coming => false,
            State::Playing => self.done == self.plan.moves.len(),
            State::Left => true,
        }
    }

    fn planned(&self) -> Option<&PlannedMove> {
        self.current.as_ref()?;
        self.plan.moves.get(self.done)
    }

    /// The move that the player is at, and the one before.
    pub fn held(&self) -> [Option<&Move>; 2] {
        let before = self.done.checked_sub(1);
        let before = before.and_then(|before| self.plan.moves.get(before));
        [self.planned(), before].map(|planned| Some(&planned?.held))
    }

    /// Begins the next move. Returns whether there is one and the last one is over.
    fn begin(&mut self, tick: u32) -> bool {
        if self.state != State::Playing || self.current.is_some() {
            return false;
        }
        let Some(PlannedMove { held, .. }) = self.plan.moves.get(self.done) else {
            return false;
        };
        let Command { yaw, pitch, .. } = self.command;
        self.command = Command {
            jump: held.jump,
            duck: held.duck,
            use_key: held.use_key,
            yaw: held.facing.map_or(yaw, f32::to_radians),
            pitch: held.pitch.map_or(pitch, f32::to_radians),
            ..self.command
        };
        let actions: Vec<&str> = held.actions.iter().map(String::as_str).collect();
        self.session.hold(&actions);
        self.current = Some(Current {
            began: tick,
            ticks_left: held.ticks(),
        });
        true
    }

    /// Returns whether the player has appeared.
    fn join(&mut self, now: Duration) -> Result<bool, Error> {
        let updated = self.session.update(now, Command::default());
        updated.map_err(|error| self.failed(error))?;
        let (Some(player), Some((_, [yaw, pitch]))) = (self.session.player(), self.session.map())
        else {
            return Ok(false);
        };
        self.player = *player;
        self.command.yaw = yaw;
        self.command.pitch = pitch;
        self.state = State::Playing;
        Ok(true)
    }

    fn update(&mut self, now: Duration) -> Result<(), Error> {
        let walk = match self.held() {
            [Some(held), _] => held.walk(&self.session, self.command.yaw),
            [None, _] => {
                // Waits for the others.
                let Command { yaw, pitch, .. } = self.command;
                self.command = Command {
                    yaw,
                    pitch,
                    ..Command::default()
                };
                self.session.hold(&[]);
                [0.0; 2]
            }
        };
        [self.command.forward, self.command.side] = walk.map(|share| (share * 127.0) as i8);
        self.limit_look();
        let updated = self.session.update(now, self.command);
        updated.map_err(|error| self.failed(error))?;
        self.command.yaw += self.session.take_turn(now + TICK);
        self.command.pitch = self.session.take_pitch(self.command.pitch);
        self.limit_look();
        if let Some(player) = self.session.player() {
            self.player = *player;
        }
        if let Some(current) = &mut self.current {
            current.ticks_left -= 1;
        }
        Ok(())
    }

    fn failed(&self, error: impl std::fmt::Display) -> Error {
        match self.plan.is_alone() {
            true => Error::failed(error),
            false => Error::failed(format!("{}: {error}", self.name())),
        }
    }

    /// As the client of a game does for players who control something.
    fn limit_look(&mut self) {
        if self.session.is_controlling() {
            let Command { yaw, pitch, .. } = &mut self.command;
            (*yaw, *pitch) = self.session.limit_look(*yaw, *pitch);
        }
    }
}
