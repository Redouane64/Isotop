// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use commands::Error;
use game_shared::health::Health;
use game_shared::protocol::{Cheat, CheatAnswer};
use glam::Vec3;
use net_api::slow::Faults;
use requests::Request;
use schemars::JsonSchema;
use serde::Serialize;
use settings::{Setting, Value};
use tracing::Level;

/// What commands know of the running game, and what they want of it.
#[derive(Debug, Default)]
pub struct Game {
    /// The name of the open map.
    pub map: Option<String>,
    /// What the server is called, if it has a name.
    pub server: Option<String>,
    /// Between the feet of the player.
    pub place: Option<Vec3>,
    /// Where they look, in radians: around, and how far up.
    pub look: [f32; 2],
    pub camera: String,
    /// On a server that somebody else may run.
    pub is_online: bool,
    /// The server's permission.
    pub allows_cheats: bool,
    /// How good the connection is, once that is known.
    pub health: Option<Health>,
    /// What is simulated on top.
    pub faults: Faults,
    pub settings: Vec<Known>,
    /// The names of the actions, and of the maps.
    pub actions: Vec<String>,
    pub maps: Vec<String>,
    /// The debugging views of the program, and whether each is on.
    pub views: Vec<(debug_shapes::View, bool)>,
    /// See [`Game::ask`].
    pub asks: Vec<Ask>,
}

/// A setting that the player can change.
#[derive(Clone, Debug)]
pub struct Known {
    pub name: String,
    pub setting: Setting,
}

/// What the client does after a command, in this order.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Request(Request),
    Set(String, Value),
    /// Back to the value that the game chose.
    Reset(String),
    Cheat(Cheat),
    /// Makes the connection of this player worse, in place of what was simulated before.
    Simulate(Faults),
}

/// What the console does itself.
#[derive(Clone, Debug)]
pub(crate) enum Own {
    Clear,
    Help(Option<String>),
    Log {
        level: Option<Level>,
        search: String,
    },
}

/// For commands that have nothing to tell.
#[derive(Serialize, JsonSchema)]
pub struct Done {}

impl Game {
    pub fn ask(&mut self, request: Request) {
        self.asks.push(Ask::Request(request));
    }

    /// Sends it to the server, which decides. Fails if it is known to refuse.
    pub fn cheat(&mut self, cheat: Cheat) -> Result<(), Error> {
        self.need_cheats()?;
        self.asks.push(Ask::Cheat(cheat));
        Ok(())
    }

    /// Fails if the server doesn't allow cheats, or there is none.
    pub fn need_cheats(&self) -> Result<(), Error> {
        if self.place.is_none() {
            return Err(Error::failed("no map is open"));
        }
        if !self.allows_cheats {
            return Err(Error::failed(CheatAnswer::NotAllowed));
        }
        Ok(())
    }

    /// The setting with this name.
    pub fn setting(&self, name: &str) -> Result<&Setting, Error> {
        let known = self.settings.iter().find(|known| known.name == name);
        let unknown =
            || Error::failed(format!("there is no setting {name:?}; settings lists them"));
        known.map(|known| &known.setting).ok_or_else(unknown)
    }
}
