// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays a map without a window, for the commands `run-game` and `screenshot`.

use crate::command_line::wrong;
use crate::events::{Event, Events, Watcher};
use crate::maps::{Loaded, load, rounded};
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

pub const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

#[derive(Deserialize, JsonSchema)]
pub struct RunGame {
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
    #[serde(default = "stand_still")]
    #[schemars(length(min = 1, max = 100))]
    pub moves: Vec<Move>,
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

fn stand_still() -> Vec<Move> {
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

/// How long a move to a place may take unless it says so, in seconds.
const LONGEST_WALK: f32 = 10.0;
/// How close to a place the player has to stand, in metres.
const NEAR: f32 = 0.1;
/// Slower than this, in metres per second, the player stands.
const STANDS: f32 = 0.1;
/// From this distance on, in metres, the player takes smaller steps.
const SMALL_STEPS: f32 = 0.2;

impl Move {
    /// How many ticks it takes at most.
    pub fn ticks(&self) -> u32 {
        (self.seconds.unwrap_or(LONGEST_WALK) * TICKS_PER_SECOND as f32).round() as u32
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
    /// Where the player appeared.
    start: Standing,
    /// Where the player was after each move.
    after: Vec<Standing>,
    /// What entities did, in the order of time. The first 100.
    events: Vec<Event>,
    /// How many events there were.
    event_count: usize,
    /// What the game left out, such as a script with a mistake.
    warnings: Vec<Warning>,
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
}

pub fn run_game(context: &Context, input: RunGame) -> Result<Played, Error> {
    let folder = input.folder.clone();
    let mut loaded = load(context, input.folder, input.map)?;
    check_moves(&input.moves, &loaded.controls)?;
    let mut game = Game::start(&mut loaded, input.start, &[])?;
    let place = |game: &Game| Standing {
        position: rounded(game.player.position),
        on_ground: game.player.on_ground,
        surface: game.session.ground().and_then(|ground| {
            let material = content::material(&loaded.assets, loaded.map.textures.get(ground)?);
            material.get().surface.clone()
        }),
        reached: None,
    };
    let start = place(&game);
    let mut after = Vec::new();
    for held in &input.moves {
        game.play(held, |_, _, _| ())?;
        after.push(Standing {
            reached: held.has_arrived(&game.session),
            ..place(&game)
        });
    }
    let Events { first, count } = game.watcher.finish(game.server.world());
    Ok(Played {
        events: first,
        event_count: count,
        warnings: warnings(loaded.mistakes, folder.as_deref()),
        map: loaded.file,
        start,
        after,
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

/// What no schema says: which inputs of a move go together, and that the game's own actions
/// have to exist.
pub fn check_moves(moves: &[Move], controls: &Controls) -> Result<(), Error> {
    let own: Vec<&str> = controls.own().map(|name| &**name).collect();
    for (i, held) in moves.iter().enumerate() {
        if held.to.is_some() && [held.forward, held.side] != [0.0; 2] {
            let expected = "without forward and side, because the player walks there";
            return Err(wrong(&format!("moves[{i}].to"), expected, "with them"));
        }
        if held.to.is_none() && held.seconds.is_none() {
            let expected = "a number from 0 to 60, unless the move has a to";
            return Err(wrong(&format!("moves[{i}].seconds"), expected, "nothing"));
        }
        if let Some(name) = held.actions.iter().find(|name| !own.contains(&&***name)) {
            let expected = match own.is_empty() {
                true => "nothing, because the game has no actions of its own".into(),
                false => own.join(" or "),
            };
            return Err(wrong(&format!("moves[{i}].actions"), &expected, name));
        }
    }
    Ok(())
}

/// One player on a server of their own, in the same program.
pub struct Game {
    server: Server,
    watcher: Watcher,
    pub session: Session,
    pub player: PlayerState,
    /// What the player did last.
    pub command: Command,
    pub now: Duration,
}

/// How long to wait for the first shapes from the server.
const TICKS_FOR_SHAPES: u32 = TICKS_PER_SECOND / 2;

impl Game {
    /// Returns as soon as the player has appeared. With debugging views to show, it also
    /// waits for the shapes of the server, which takes some ticks.
    pub fn start(
        loaded: &mut Loaded,
        place: Option<Place>,
        views: &[String],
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
            max_players: 1,
            entity_types: std::mem::take(&mut loaded.entity_types),
        };
        let mut server = Server::new(transport, loaded.physics, config).map_err(Error::failed)?;
        let mut watcher = Watcher::new(server.world(), &loaded.map);
        let body = Arc::new(Body::load(&loaded.assets));
        let animations = Arc::clone(body.animations());
        server.set_player_body(Arc::clone(&body));
        if let Ok(rigid) = loaded.registry.take() {
            server.let_fall(rigid, &loaded.map);
        }
        let [for_server, for_client] = std::mem::take(&mut loaded.item_scripts);
        server.set_item_scripts(for_server);
        server.set_actions(loaded.controls.own().map(|name| name.to_string()));
        if let Some(place) = place.map(game_start::Place::from) {
            server.start_first(place.eye, place.yaw, place.pitch);
        }
        // Otherwise it sends no shapes.
        server.allow_cheats(!views.is_empty());
        let (map, checksum) = (loaded.map.clone(), loaded.checksum);
        let load_map = move |_: &str| Ok((map.clone(), checksum));
        let session = Session::new(open()?, address, loaded.physics, Box::new(load_map));
        let mut session = session.map_err(Error::failed)?;
        session.set_animations(animations);
        session.set_body(&body);
        session.set_item_scripts(for_client);
        session.show_shapes(views.iter().cloned());

        let mut now = Duration::ZERO;
        // Fails by itself if the server does not answer.
        let (player, [yaw, pitch]) = loop {
            now += TICK;
            server.update(now);
            watcher.look(server.world());
            session
                .update(now, Command::default())
                .map_err(Error::failed)?;
            if let (Some(player), Some((_, look))) = (session.player(), session.map()) {
                break (*player, look);
            }
        };
        watcher.start(server.world());
        let mut game = Self {
            server,
            watcher,
            session,
            player,
            command: Command {
                yaw,
                pitch,
                ..Default::default()
            },
            now,
        };
        if !views.is_empty() {
            for _ in 0..TICKS_FOR_SHAPES {
                if game.session.has_shapes() {
                    break;
                }
                game.step(|_, _, _| ())?;
            }
        }
        Ok(game)
    }

    /// `after_tick` gets the session, what the player did and the time after every tick.
    pub fn play(
        &mut self,
        held: &Move,
        mut after_tick: impl FnMut(&mut Session, &Command, Duration),
    ) -> Result<(), Error> {
        let Command { yaw, pitch, .. } = &mut self.command;
        *yaw = held.facing.map_or(*yaw, f32::to_radians);
        *pitch = held.pitch.map_or(*pitch, f32::to_radians);
        self.command = Command {
            jump: held.jump,
            duck: held.duck,
            use_key: held.use_key,
            ..self.command
        };
        let actions: Vec<&str> = held.actions.iter().map(String::as_str).collect();
        self.session.hold(&actions);
        for _ in 0..held.ticks() {
            let walk = held.walk(&self.session, self.command.yaw);
            [self.command.forward, self.command.side] = walk.map(|share| (share * 127.0) as i8);
            self.step(&mut after_tick)?;
            if held.has_arrived(&self.session) == Some(true) {
                break;
            }
        }
        Ok(())
    }

    fn step(
        &mut self,
        mut after_tick: impl FnMut(&mut Session, &Command, Duration),
    ) -> Result<(), Error> {
        self.now += TICK;
        self.server.update(self.now);
        self.watcher.look(self.server.world());
        for ask in self.server.take_asks() {
            tracing::info!(?ask, "not done, because this game only runs for a moment");
        }
        self.limit_look();
        let updated = self.session.update(self.now, self.command);
        updated.map_err(Error::failed)?;
        self.command.yaw += self.session.take_turn(self.end_of_tick());
        self.command.pitch = self.session.take_pitch(self.command.pitch);
        self.limit_look();
        after_tick(&mut self.session, &self.command, self.now);
        if let Some(player) = self.session.player() {
            self.player = *player;
        }
        Ok(())
    }

    /// As the client of a game does for players who control something.
    fn limit_look(&mut self) {
        if self.session.is_controlling() {
            let Command { yaw, pitch, .. } = &mut self.command;
            (*yaw, *pitch) = self.session.limit_look(*yaw, *pitch);
        }
    }

    /// The moment to ask the session about, so that everything is where the last
    /// tick put it. The picture on a screen is always on its way there.
    pub fn end_of_tick(&self) -> Duration {
        self.now + TICK
    }
}
