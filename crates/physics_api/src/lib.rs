// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the game and whatever moves things around.
//!
//! The client and the server run the same physics module, so that a client can
//! show its own movement at once and rarely has to correct it.

use glam::Vec3;
use map_api::{Force, Liquid, MAX_COORDINATE, Map, MapError};

mod carrying;
mod motion;
mod pose;
pub use carrying::{MAX_CARRIED_SIZE, carried_place, carried_reach};
pub use motion::{Behind, Faces, Follow, Line, MAX_PER_TICK, Motion, Tumble, Turn, Way};
pub use pose::Pose;

/// The space a player takes up, in metres: Half-Life's 32 by 32 by 72 units,
/// at one inch a unit.
pub const PLAYER_WIDTH: f32 = 0.8128;
pub const STANDING_HEIGHT: f32 = 1.8288;
pub const DUCKED_HEIGHT: f32 = 0.9144;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerState {
    /// The middle of the feet.
    pub position: Vec3,
    /// On the ground, relative to the mover that the player stands on.
    pub velocity: Vec3,
    pub on_ground: bool,
    pub ducked: bool,
    /// Jumping again needs a new press.
    pub jump_held: bool,
    /// Jumped off a ladder and is still at it, so must not grab it again.
    pub off_ladder: bool,
}

impl PlayerState {
    pub fn at(position: Vec3) -> Self {
        Self {
            position,
            velocity: Vec3::ZERO,
            on_ground: false,
            ducked: false,
            jump_held: false,
            off_ladder: false,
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

    pub fn eye(&self) -> Vec3 {
        self.position + Vec3::Z * self.eye_height()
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
    /// Uses what the player looks at. It doesn't change how the player moves.
    pub use_key: bool,
}

impl Command {
    /// Where the player looks, with a length of 1.
    pub fn direction(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(cos_yaw * cos_pitch, sin_yaw * cos_pitch, sin_pitch)
    }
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
    /// physics knows no more about it. `None` in the air, on other players and on
    /// models, which have textures of their own.
    pub ground: Option<usize>,
}

/// How a player is in water, slime or lava.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wet {
    /// The volume with the surface, as its position in `Map::volumes`.
    pub volume: usize,
    pub liquid: Liquid,
    /// How far the surface is above the feet, in metres.
    pub feet: f32,
    /// How far it is above the eyes. 0 for someone who can breathe.
    pub eyes: f32,
    /// Deep enough to swim. Others only wade.
    pub swims: bool,
}

/// The water at some point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterHere {
    /// How far the surface is above the point.
    pub depth: f32,
    /// As in `map_api::VolumeKind`.
    pub drag: f32,
    pub current: Vec3,
}

/// Where a small box meets a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// How much of the way was free, from 0 to 1.
    pub share: f32,
    /// Out of the surface, with a length of 1. Zero if the box was already inside
    /// something, and then `share` is 0 too.
    pub normal: Vec3,
    /// The mover it belongs to, if it can move.
    pub mover: Option<usize>,
    /// What is there, as in [`Touched::ground`]. `None` for models, and with a normal of zero.
    pub texture: Option<usize>,
}

pub trait Physics {
    /// Moves a player by `seconds`. The same input always gives the same
    /// result, as long as the movers are in the same places. `others` are solid,
    /// such as the other players.
    fn move_player(
        &self,
        player: &mut PlayerState,
        command: &Command,
        others: &[Bounds],
        seconds: f32,
    ) -> Touched;

    /// Moves the shapes of one entity, from where they are to `to`. Players who
    /// stand on them, or on the head of someone who does, come along, and players in
    /// the way are pushed. If one of them has no room, nothing moves and this returns false.
    ///
    /// `mover` is a position in `Map::movers`, and poses are relative to
    /// where the map puts them. Unknown movers are ignored.
    fn move_mover(&mut self, mover: usize, to: Pose, players: &mut [&mut PlayerState]) -> bool {
        self.move_movers(&[(mover, to)], players)
    }

    /// The same for several, one after the other, such as the wagons of a train. Each
    /// player is carried by one of them at most. If anyone has no room, nothing moves at all.
    fn move_movers(&mut self, moves: &[(usize, Pose)], players: &mut [&mut PlayerState]) -> bool;

    /// The first shape in the way of the box around a mover, on the way from
    /// `pose` by `by`. Its own shapes, those of `without` and players are not in the
    /// way. As with `sweep`, the normal is zero if it starts inside something.
    fn sweep_mover(
        &self,
        mover: usize,
        pose: Pose,
        by: Vec3,
        without: Option<usize>,
    ) -> Option<Contact>;

    /// The mover that something lies a little too low in, by up to `most`, and how far up
    /// it has to go to lie on it. A floor that turns comes up below one edge of what stays
    /// upright on it. `None` if there is none, or only walls and steep slopes.
    fn sunk_into(&self, mover: usize, pose: Pose, most: f32) -> Option<(usize, f32)>;

    /// Whether a mover is inside the box around another one, by more than rounding.
    fn is_in_mover(&self, mover: usize, other: usize) -> bool;

    /// `None` for a point that is not under water.
    fn water(&self, point: Vec3) -> Option<WaterHere>;

    /// What the forces of the map do to something that takes up this space. Those that move
    /// with the mover `without` are left out: nothing moves itself.
    fn force(&self, space: &Bounds, without: Option<usize>) -> Force;

    /// How strong the forces and currents are that something switches, from -1 to 1, by
    /// position in `Map::flows`. Those after the end of the list are as the map says.
    fn set_strengths(&mut self, strengths: &[f32]);

    /// Puts a mover somewhere without touching any player.
    fn place_mover(&mut self, mover: usize, to: Pose);

    /// Says where a mover was `seconds` ago. Whoever leaves it keeps its speed, and
    /// whoever lands on it slides until they have the same. It counts until the mover
    /// goes elsewhere, so say it for every mover after each step, also for those that
    /// have stopped.
    fn set_before(&mut self, mover: usize, before: Pose, seconds: f32);

    /// Whether the player stands on the head of someone with this box around them.
    fn stands_on(&self, player: &PlayerState, below: &Bounds) -> bool;

    /// Takes along whoever stands on the head of someone who has walked away by `by`.
    /// `from` was the box around them before.
    fn carry(&self, from: &Bounds, by: Vec3, players: &mut [&mut PlayerState]);

    /// The mover that a player stands on.
    fn ridden(&self, player: &PlayerState) -> Option<usize>;

    /// `None` for a player who is not in water, slime or lava.
    fn wet(&self, player: &PlayerState) -> Option<Wet>;

    /// The first thing in the way of a small box, such as a broken piece, that
    /// goes from `from` to `from + by`. `half` is half its size. Players are not
    /// in the way.
    fn sweep(&self, from: Vec3, by: Vec3, half: Vec3) -> Option<Contact>;

    /// The mover that is first in the way of a look from `from` to `from + by`.
    /// `None` if there is nothing, or another part of the map comes first.
    /// Players are not in the way.
    fn looked_at(&self, from: Vec3, by: Vec3) -> Option<usize>;

    /// Whether a player can appear with their feet here.
    fn check_start(&self, position: Vec3) -> Result<(), BadStart>;

    /// The first shape that a line from `from` to `from + by` gets to. Unlike
    /// `looked_at` it passes through the shapes that it starts in. Players are not
    /// in the way.
    fn trace(&self, from: Vec3, by: Vec3) -> Option<Contact>;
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
