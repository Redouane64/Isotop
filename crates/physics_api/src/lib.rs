// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the game and whatever moves things around.
//!
//! The client and the server run the same physics module, so that a client can
//! show its own movement at once and rarely has to correct it.

use glam::Vec3;
use map_api::{Map, MapError};

/// The space a player takes up, in metres: Half-Life's 32 by 32 by 72 units,
/// at one inch a unit.
pub const PLAYER_WIDTH: f32 = 0.8128;
pub const STANDING_HEIGHT: f32 = 1.8288;
pub const DUCKED_HEIGHT: f32 = 0.9144;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerState {
    /// The middle of the feet.
    pub position: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub ducked: bool,
    /// Jumping again needs a new press.
    pub jump_held: bool,
}

impl PlayerState {
    pub fn at(position: Vec3) -> Self {
        Self {
            position,
            velocity: Vec3::ZERO,
            on_ground: false,
            ducked: false,
            jump_held: false,
        }
    }

    pub fn bounds(&self) -> Bounds {
        let height = if self.ducked {
            DUCKED_HEIGHT
        } else {
            STANDING_HEIGHT
        };
        let half = Vec3::new(PLAYER_WIDTH / 2.0, PLAYER_WIDTH / 2.0, 0.0);
        Bounds {
            min: self.position - half,
            max: self.position + half + Vec3::Z * height,
        }
    }

    pub fn eye_height(&self) -> f32 {
        if self.ducked { 0.762 } else { 1.6256 }
    }
}

/// What a player wants to do during one step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Command {
    /// From -127, full speed backwards, to 127.
    pub forward: i8,
    /// From -127, full speed to the left, to 127.
    pub side: i8,
    /// As in `render_api::Camera`. Must be finite.
    pub yaw: f32,
    pub pitch: f32,
    pub jump: bool,
    pub duck: bool,
}

/// An upright box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    pub fn overlaps(&self, other: &Self) -> bool {
        self.min.cmplt(other.max).all() && other.min.cmplt(self.max).all()
    }
}

/// What a player touched while moving, for sounds and effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// What the player stands on now, as its position in `Map::textures`. The
    /// physics knows no more about it. `None` in the air and on other players.
    pub ground: Option<usize>,
}

pub trait Physics {
    /// Moves a player by `seconds`. The same input always gives the same
    /// result. `others` are solid, such as the other players.
    fn move_player(
        &self,
        player: &mut PlayerState,
        command: &Command,
        others: &[Bounds],
        seconds: f32,
    ) -> Touched;

    /// Whether a player can appear with their feet here.
    fn check_start(&self, position: Vec3) -> Result<(), BadStart>;
}

/// Why nobody can start at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadStart {
    /// A standing player would be inside a shape.
    Blocked,
    /// The player would fall forever.
    NoFloor,
}

/// Finds the first spawn that would trap a player or let them fall out of the
/// map. This is separate from reading a map, because only the physics knows.
pub fn check_spawns(map: &Map, physics: &dyn Physics) -> Result<(), MapError> {
    let rounded_up = |metres: f32| (metres * 100.0).ceil() / 100.0;
    for spawn in &map.spawns {
        let (message, fix) = match physics.check_start(spawn.position) {
            Ok(()) => continue,
            Err(BadStart::Blocked) => (
                "a player who appears at this spawn is stuck in a shape",
                format!(
                    "move the spawn up or away from the shape: a player is {} metres \
                     wide and {} high",
                    rounded_up(PLAYER_WIDTH),
                    rounded_up(STANDING_HEIGHT),
                ),
            ),
            Err(BadStart::NoFloor) => (
                "there is no floor below this spawn",
                "put a box below the spawn, or move the spawn above one".into(),
            ),
        };
        return Err(MapError {
            line: spawn.line,
            message: message.into(),
            fix: Some(fix),
        });
    }
    Ok(())
}

/// What a physics crate exports.
#[derive(Clone, Copy)]
pub struct Backend {
    pub name: &'static str,
    pub create: fn(&Map) -> Box<dyn Physics>,
}
