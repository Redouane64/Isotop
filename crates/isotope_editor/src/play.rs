// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays a map: without a window for the commands `run-game` and `screenshot`, and
//! in one for `play-map`.

use crate::maps::{Loaded, load, load_parts, rounded};
use commands::{Command as EditorCommand, Context, Error};
use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use game_start::Options;
use glam::Vec3;
use hitboxes::Body;
use net_api::LocalNetwork;
use physics_api::{Command, PlayerState};
use platform_api::{Platform, WindowOptions};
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
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    /// Where to start instead of a player start, such as to test one part of the map.
    #[serde(default)]
    start: Option<Place>,
    /// What the player does, in this order. Stands still for 3 seconds unless
    /// given.
    #[serde(default = "stand_still")]
    #[schemars(length(min = 1, max = 100))]
    moves: Vec<Move>,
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
        seconds: 3.0,
        forward: 0.0,
        side: 0.0,
        facing: None,
        pitch: None,
        jump: false,
        duck: false,
        use_key: false,
        fire: false,
        reload: false,
    }]
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Move {
    /// How long.
    #[schemars(range(min = 0.0, max = 60.0))]
    pub seconds: f32,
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
    /// How far up the player looks, in degrees. As before unless given.
    #[serde(default)]
    #[schemars(range(min = -89.0, max = 89.0))]
    pitch: Option<f32>,
    /// Holds the key to jump.
    #[serde(default)]
    jump: bool,
    /// Holds the key to duck.
    #[serde(default)]
    duck: bool,
    /// Holds the key to use what the player looks at.
    #[serde(default, rename = "use")]
    use_key: bool,
    /// Holds the left mouse button, which throws what the player carries, or else
    /// fires their weapon.
    #[serde(default)]
    fire: bool,
    /// Holds the key to reload the weapon.
    #[serde(default)]
    reload: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct Played {
    /// The map that was played.
    map: String,
    /// Where the player appeared.
    start: Standing,
    /// Where the player was after each move.
    after: Vec<Standing>,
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
}

pub fn run_game(context: &Context, input: RunGame) -> Result<Played, Error> {
    let mut loaded = load(context, input.folder, input.map)?;
    let mut game = Game::start(&mut loaded, input.start)?;
    let place = |game: &Game| Standing {
        position: rounded(game.player.position),
        on_ground: game.player.on_ground,
        surface: game.session.ground().and_then(|ground| {
            let material = content::material(&loaded.assets, loaded.map.textures.get(ground)?);
            material.get().surface.clone()
        }),
    };
    let start = place(&game);
    let mut after = Vec::new();
    for held in &input.moves {
        game.play(held, |_, _, _| ())?;
        after.push(place(&game));
    }
    Ok(Played {
        map: loaded.file,
        start,
        after,
    })
}

#[derive(Deserialize, JsonSchema)]
struct PlayMap {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    /// Where to start instead of a player start.
    #[serde(default)]
    start: Option<Place>,
}

#[derive(Serialize, JsonSchema)]
struct Tried {
    /// Where the player was at the end: the middle of the feet, in metres. None
    /// if the window was closed before the map was there.
    position: Option<[f64; 3]>,
}

/// Only for the command line, because systems want windows on the main thread and
/// the window stays until a person closes it. Agents have `run-game`.
///
/// The window of the editor starts this in a process of its own, so that a crash of
/// the game loses no work.
pub fn play_map() -> EditorCommand {
    EditorCommand::read_only(
        "play-map",
        "Opens a window where a person tries out a map. Pressing Escape twice closes it.",
        |context, input: PlayMap| {
            let (maps, mut registry) = load_parts(context, input.folder.as_deref())?;
            let options = Options {
                map: input.map,
                is_trial: true,
                place: input.start.map(Into::into),
                ..Options::with_settings(maps)?
            };
            let platform: Box<dyn Platform> = registry.take().map_err(Error::failed)?;
            let client = game_start::start(&mut registry, options, |_| {});
            let mut client = client.map_err(Error::failed)?;
            let window = WindowOptions {
                title: "Isotope".into(),
                width: 1280,
                height: 720,
            };
            platform.run(window, &mut client).map_err(Error::failed)?;
            let player = client.session().player();
            Ok(Tried {
                position: player.map(|player| rounded(player.position)),
            })
        },
    )
}

/// One player on a server of their own, in the same program.
pub struct Game {
    server: Server,
    pub session: Session,
    pub player: PlayerState,
    /// What the player did last.
    pub command: Command,
    now: Duration,
}

impl Game {
    /// Returns as soon as the player has appeared.
    pub fn start(loaded: &mut Loaded, place: Option<Place>) -> Result<Self, Error> {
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
        let body = Body::load(&loaded.assets);
        let animations = Arc::clone(body.animations());
        server.set_player_body(body);
        server.set_weapons(loaded.weapons.clone());
        let place = place.map(game_start::Place::from);
        let place = place.filter(|place| server.start_first(place.eye, place.yaw));
        let (map, checksum) = (loaded.map.clone(), loaded.checksum);
        let load_map = move |_: &str| Ok((map.clone(), checksum));
        let session = Session::new(open()?, address, loaded.physics, Box::new(load_map));
        let mut session = session.map_err(Error::failed)?;
        session.set_animations(animations);
        session.set_weapons(loaded.weapons.clone());

        let mut now = Duration::ZERO;
        // Fails by itself if the server does not answer.
        let (player, yaw) = loop {
            now += TICK;
            server.update(now);
            session
                .update(now, Command::default())
                .map_err(Error::failed)?;
            if let (Some(player), Some((_, yaw))) = (session.player(), session.map()) {
                break (*player, yaw);
            }
        };
        Ok(Self {
            server,
            session,
            player,
            command: Command {
                yaw,
                pitch: place.map_or(0.0, |place| place.pitch),
                ..Default::default()
            },
            now,
        })
    }

    /// `after_tick` gets the session, what the player did and the time after every tick.
    pub fn play(
        &mut self,
        held: &Move,
        mut after_tick: impl FnMut(&mut Session, &Command, Duration),
    ) -> Result<(), Error> {
        self.command = Command {
            forward: (held.forward * 127.0) as i8,
            side: (held.side * 127.0) as i8,
            yaw: held.facing.map_or(self.command.yaw, f32::to_radians),
            pitch: held.pitch.map_or(self.command.pitch, f32::to_radians),
            jump: held.jump,
            duck: held.duck,
            use_key: held.use_key,
            fire: held.fire,
            reload: held.reload,
        };
        for _ in 0..(held.seconds * TICKS_PER_SECOND as f32).round() as u32 {
            self.now += TICK;
            self.server.update(self.now);
            let updated = self.session.update(self.now, self.command);
            updated.map_err(Error::failed)?;
            after_tick(&mut self.session, &self.command, self.now);
            if let Some(player) = self.session.player() {
                self.player = *player;
            }
        }
        Ok(())
    }

    /// The moment to ask the session about, so that everything is where the last
    /// tick put it. The picture on a screen is always on its way there.
    pub fn end_of_tick(&self) -> Duration {
        self.now + TICK
    }
}
