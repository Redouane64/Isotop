// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays a map in a window, for the command `play-map`, or in one for each player.

use crate::maps::{load_parts, maps_of, rounded};
use crate::play::Place;
use crate::together::{Plan, Together};
use crate::trial::Trial;
use commands::{Command, Error};
use game_client::Client;
use game_start::Options;
use modules::Registry;
use platform_api::{Platform, WindowOptions};
use project::Workspace;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

/// As many as one address may take of the places on a server.
pub const MAX_PLAYERS: u8 = 4;

#[derive(Deserialize, JsonSchema)]
struct PlayMap {
    /// Name of the project's folder. The engine's own maps unless given.
    #[serde(default)]
    folder: Option<String>,
    /// The map, such as maps/start.map. The one that opens first unless given.
    #[serde(default)]
    map: Option<String>,
    /// Where to start instead of a player start. Only for the first player.
    #[serde(default)]
    start: Option<Place>,
    /// How many play. Each gets a window, and closing the first one closes all.
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = MAX_PLAYERS))]
    players: u8,
    /// Milliseconds that packets need to the server and back, as if it was far away.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1000))]
    delay: u32,
    /// Percent of the packets that get lost each way.
    #[serde(default)]
    #[schemars(range(min = 0, max = 50))]
    loss: u32,
    /// Closes the game as soon as standard input ends, so that it ends with the program
    /// that started it.
    #[serde(default)]
    until_input_ends: bool,
}

fn one() -> u8 {
    1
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
pub fn play_map() -> Command {
    Command::read_only(
        "play-map",
        "Opens a window where a person tries out a map, or one for each of several players. \
         Pressing Escape twice closes it.",
        |context, input: PlayMap| {
            if input.until_input_ends {
                end_with_input()?;
            }
            let (maps, mut registry) = load_parts(context, input.folder.as_deref())?;
            let place = input.start.map(game_start::Place::from);
            let is_simple = input.players == 1 && input.delay == 0 && input.loss == 0;
            let together = if is_simple {
                None
            } else {
                let plan = Plan {
                    maps: maps_of(context, input.folder.as_deref())?,
                    map: input.map.clone(),
                    place,
                    players: input.players.into(),
                    delay: Duration::from_millis(input.delay.into()) / 2,
                    loss_percent: input.loss.into(),
                };
                let workspace = context.get::<Workspace>()?.folder().to_path_buf();
                let program = std::env::current_exe().map_err(Error::failed)?;
                let (folder, players) = (input.folder.clone(), input.players);
                let start_others = move |server: SocketAddr| {
                    let input = json!({ "folder": folder, "port": server.port() });
                    let start = |_| Trial::start(&program, &workspace, JOIN, &input);
                    (1..players).map(start).collect()
                };
                Some(Together::start(plan, start_others).map_err(Error::failed)?)
            };
            let options = Options {
                map: input.map,
                local_server: together.as_ref().map(|together| together.address),
                is_trial: true,
                place,
                ..Options::with_settings(maps)?
            };
            let client = game_start::start(&mut registry, options, |_| {});
            let mut client = client.map_err(Error::failed)?;
            if let Some(together) = &together {
                client.look_up(together.pitch);
            }
            let tried = play(&mut registry, client, [1280, 720])?;
            together
                .map_or(Ok(()), Together::end)
                .map_err(Error::failed)?;
            Ok(tried)
        },
    )
}

const JOIN: &str = "join-play-map";

#[derive(Deserialize, JsonSchema)]
struct JoinPlayMap {
    /// The same as for the first player.
    #[serde(default)]
    folder: Option<String>,
    /// Where the first player's game listens on this computer.
    port: u16,
}

pub fn join_play_map() -> Command {
    Command::read_only(
        JOIN,
        "Opens the window of another player in a game of play-map, until standard input ends. \
         play-map runs this by itself.",
        |context, input: JoinPlayMap| {
            end_with_input()?;
            let (maps, mut registry) = load_parts(context, input.folder.as_deref())?;
            let options = Options {
                local_server: Some((Ipv4Addr::LOCALHOST, input.port).into()),
                ..Options::with_settings(maps)?
            };
            let client = game_start::start(&mut registry, options, |_| {});
            let mut client = client.map_err(Error::failed)?;
            // Without taking the mouse, which someone uses in the first window.
            client.end_on_escape();
            // Smaller than the first, so that people can tell which one closes all.
            play(&mut registry, client, [960, 540])
        },
    )
}

fn play(
    registry: &mut Registry,
    mut client: Client,
    [width, height]: [u32; 2],
) -> Result<Tried, Error> {
    let platform: Box<dyn Platform> = registry.take().map_err(Error::failed)?;
    let window = WindowOptions {
        title: client.title().into(),
        width,
        height,
        icon: None,
    };
    platform.run(window, &mut client).map_err(Error::failed)?;
    let player = client.session().and_then(|session| session.player());
    Ok(Tried {
        position: player.map(|player| rounded(player.position)),
    })
}

/// A game has nothing to save, so it can end at any moment. Its standard input ends when
/// the program that started it does, even in a crash.
fn end_with_input() -> Result<(), Error> {
    let wait = || {
        let _ = io::copy(&mut io::stdin(), &mut io::sink());
        std::process::exit(0);
    };
    let thread = std::thread::Builder::new().name("input".into());
    thread.spawn(wait).map_err(Error::failed)?;
    Ok(())
}
