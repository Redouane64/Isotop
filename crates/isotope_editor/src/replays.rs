// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays a recorded game again without a window.

use crate::command_line::wrong;
use crate::maps::{load, maps_of};
use crate::play::{TICK, warnings};
use commands::{Command, Context, Error};
use game_server::{Config, Differs, Server};
use game_shared::TICKS_PER_SECOND;
use hitboxes::Body;
use net_api::LocalNetwork;
use project::{Warning, Workspace};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

pub fn command() -> Command {
    Command::read_only(
        "replay-game",
        "Plays a recorded game again without a window, faster than real time, and says whether \
         it goes on as it did, or else the first moment that is different. Recordings come from \
         isotope-game and isotope-server with --record.",
        replay_game,
    )
}

#[derive(Deserialize, JsonSchema)]
struct ReplayGame {
    /// The file, such as recordings/start-2027-01-31-183000.recording.
    file: String,
    /// Name of the project's folder that the game belongs to. The engine's own maps unless
    /// given.
    #[serde(default)]
    folder: Option<String>,
    /// Fail if anything is different, such as in an automatic test.
    #[serde(default)]
    must_match: bool,
}

#[derive(Serialize, JsonSchema)]
struct Replayed {
    /// The map that was played.
    map: String,
    /// How long the game was.
    seconds: f64,
    /// The version of the engine that recorded it.
    recorded_with: String,
    /// The system that recorded it.
    recorded_on: String,
    /// The first moment that is different, if there is one.
    difference: Option<Difference>,
    /// How far a player was at most from where they were in the recording, in metres. This
    /// is compared once a second. Missing if someone else was there.
    farthest: Option<f32>,
    /// Texts of players that the recording leaves out. Scripts may have read them.
    texts_left_out: u32,
    /// Players whose names the recording leaves out. They have other ones now, which scripts
    /// may have read.
    names_left_out: u32,
    /// What is not as it was for the recording, and can make a difference.
    doubts: Vec<String>,
    /// Mistakes in the files of the project.
    warnings: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct Difference {
    /// From the start of the game.
    seconds: f64,
    /// Ticks from the start of the game. The first one is 1.
    tick: u32,
    /// What is different then.
    what: What,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum What {
    /// Where a player is or looks, the random numbers, or how many entities there are.
    Players,
    /// Something else in the world, in the second before.
    World,
}

fn replay_game(context: &Context, input: ReplayGame) -> Result<Replayed, Error> {
    let ReplayGame {
        file,
        folder,
        must_match,
    } = input;
    let opened = context.get::<Workspace>()?.open_file("file", &file)?;
    let recording = recordings::open(opened).map_err(|error| {
        let error = error.to_string();
        wrong("file", "a recorded game", &format!("{file} ({error})"))
    })?;
    let header = recording.header.clone();
    let doubts = game_start::doubts(&maps_of(context, folder.as_deref())?, &recording);
    let mut loaded = load(context, folder.clone(), Some(header.map.clone()))?;

    let LocalNetwork(network) = loaded.registry.take().map_err(Error::failed)?;
    let any = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let config = Config {
        map: &loaded.map,
        map_name: loaded.name.clone(),
        map_checksum: loaded.checksum,
        max_players: header.max_players.into(),
        entity_types: std::mem::take(&mut loaded.entity_types),
    };
    let transport = network.open(any).map_err(Error::failed)?;
    let mut server = Server::new(transport, loaded.physics, config).map_err(Error::failed)?;
    server.set_player_body(Body::load(&loaded.assets));
    if let Ok(rigid) = loaded.registry.take() {
        server.let_fall(rigid, &loaded.map);
    }
    let [for_server, _] = std::mem::take(&mut loaded.item_scripts);
    server.set_item_scripts(for_server);
    server.set_actions(loaded.controls.own().map(|name| name.to_string()));
    server.replay(recording).map_err(Error::failed)?;

    let mut now = Duration::ZERO;
    let progress = loop {
        now += TICK;
        server.update(now);
        let progress = server.progress().cloned().unwrap_or_default();
        if progress.has_ended() {
            break progress;
        }
    };
    let seconds = |ticks: u32| f64::from(ticks) / f64::from(TICKS_PER_SECOND);
    let difference = progress.difference.map(|difference| Difference {
        seconds: seconds(difference.tick),
        tick: difference.tick,
        what: match difference.what {
            Differs::Players => What::Players,
            Differs::World => What::World,
        },
    });
    if let Some(Difference {
        seconds,
        tick,
        what,
    }) = difference.as_ref().filter(|_| must_match)
    {
        let what = match what {
            What::Players => "a player, chance or the number of entities",
            What::World => "something in the world",
        };
        let doubts: String = doubts
            .iter()
            .map(|doubt| format!(". Note: {doubt}"))
            .collect();
        return Err(Error::failed(format!(
            "the game is different from tick {tick} on, after {seconds:.2} seconds: {what} is not \
             as in the recording{doubts}"
        )));
    }
    Ok(Replayed {
        map: loaded.file,
        seconds: seconds(progress.ticks),
        recorded_with: header.engine,
        recorded_on: header.system,
        difference,
        farthest: progress.farthest.is_finite().then_some(progress.farthest),
        texts_left_out: progress.left_out,
        names_left_out: progress.names_left_out,
        doubts,
        warnings: warnings(loaded.mistakes, folder.as_deref()),
    })
}
