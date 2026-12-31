// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the game and its cameras, such as the one at the
//! player's eyes and the one that follows behind.
//!
//! A camera only decides what this player sees. All that a server knows of it is
//! [`CameraType::reach`].
//!
//! A module adds a camera like this:
//!
//! ```
//! use camera_api::{CameraMode, CameraType, Cameras, Placement, Player};
//! use physics_api::Physics;
//!
//! struct FromAbove;
//! impl CameraMode for FromAbove {
//!     fn place(&mut self, player: &Player, _: &dyn Physics, _: f32) -> Placement {
//!         Placement {
//!             position: player.eye + glam::Vec3::Z * 5.0,
//!             yaw: player.yaw,
//!             pitch: -1.5,
//!             shows_player: true,
//!         }
//!     }
//! }
//!
//! // In `Module::register`, on `registry.slot::<Cameras>()`.
//! let mut cameras = Cameras::default();
//! cameras.add(CameraType {
//!     name: "from_above",
//!     reach: 5.0,
//!     create: || Box::new(FromAbove),
//! })?;
//! # Ok::<(), String>(())
//! ```

mod aim;
mod arm;

pub use aim::{Aim, aim};
pub use arm::{Arm, CAMERA_HALF};

use glam::Vec3;
use physics_api::Physics;

/// What a camera knows about the player it belongs to, at this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player {
    /// The middle of the feet.
    pub feet: Vec3,
    pub eye: Vec3,
    /// Where the player looks, as in `render_api::Camera`.
    pub yaw: f32,
    pub pitch: f32,
}

impl Player {
    /// Whether a camera there is so close that it would show the inside of the
    /// player's model.
    pub fn is_too_close(&self, camera: Vec3) -> bool {
        const NEAR: f32 = 0.55;
        let body = self.eye - self.feet;
        let along = (camera - self.feet).dot(body) / body.length_squared().max(f32::EPSILON);
        let nearest = self.feet + body * along.clamp(0.0, 1.0);
        camera.distance(nearest) < NEAR
    }
}

/// Where a camera is and looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Whether to draw the player's own model.
    pub shows_player: bool,
}

/// Directions with a length of 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axes {
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

impl Axes {
    /// Of someone who looks there.
    pub fn new(yaw: f32, pitch: f32) -> Self {
        let (sin_yaw, cos_yaw) = yaw.sin_cos();
        let (sin_pitch, cos_pitch) = pitch.sin_cos();
        let forward = Vec3::new(cos_yaw * cos_pitch, sin_yaw * cos_pitch, sin_pitch);
        let right = Vec3::new(sin_yaw, -cos_yaw, 0.0);
        Self {
            forward,
            right,
            up: right.cross(forward),
        }
    }
}

pub trait CameraMode {
    /// Runs for every picture. `seconds` have passed since the last one. The
    /// first time after the player chose this camera, it is a new one, which has
    /// to be in its place at once.
    fn place(&mut self, player: &Player, physics: &dyn Physics, seconds: f32) -> Placement;
}

/// A camera that the player can choose.
#[derive(Clone, Copy)]
pub struct CameraType {
    /// What projects call it, such as `follow`.
    pub name: &'static str,
    /// The furthest that this camera ever is from the player's eyes, in metres, or
    /// `f32::INFINITY` without a limit. A server uses it to keep secret who is behind
    /// walls, so if it is too short, others appear too late.
    pub reach: f32,
    pub create: fn() -> Box<dyn CameraMode>,
}

/// The view through the player's own eyes.
pub const FIRST_PERSON: CameraType = CameraType {
    name: "first_person",
    reach: 0.0,
    create: || Box::new(FirstPerson),
};

struct FirstPerson;

impl CameraMode for FirstPerson {
    fn place(&mut self, player: &Player, _: &dyn Physics, _: f32) -> Placement {
        Placement {
            position: player.eye,
            yaw: player.yaw,
            pitch: player.pitch,
            shows_player: false,
        }
    }
}

/// The cameras of a program, or those that a project allows. There always is
/// one. A module adds to the list with `Registry::slot`.
#[derive(Clone)]
pub struct Cameras(Vec<CameraType>);

impl Default for Cameras {
    /// Only [`FIRST_PERSON`].
    fn default() -> Self {
        Self(vec![FIRST_PERSON])
    }
}

impl Cameras {
    pub fn add(&mut self, camera: CameraType) -> Result<(), String> {
        if self.position(camera.name).is_some() {
            return Err(format!("there already is a camera {:?}", camera.name));
        }
        self.0.push(camera);
        Ok(())
    }

    /// Puts a camera in the place of the one with the same name. A module that
    /// does this must need `cameras`, so that it comes after the original.
    pub fn replace(&mut self, camera: CameraType) -> Result<(), String> {
        let found = self.position(camera.name);
        let found = found.ok_or_else(|| format!("there is no camera {:?}", camera.name))?;
        self.0[found] = camera;
        Ok(())
    }

    /// Only those with these names, in this order.
    pub fn only(&self, names: &[&str]) -> Result<Self, String> {
        let find = |name: &&str| match self.get(name) {
            Some(camera) => Ok(*camera),
            None => Err(format!("there is no camera {name:?}")),
        };
        let found: Vec<_> = names.iter().map(find).collect::<Result<_, _>>()?;
        match found.is_empty() {
            true => Err("there has to be a camera".into()),
            false => Ok(Self(found)),
        }
    }

    /// Those that a project allows, of which it gives the names. That is first person
    /// only unless it says otherwise, because its maps and rules may count on it.
    pub fn allowed(&self, names: Option<Vec<&str>>) -> Result<Self, String> {
        self.only(&names.unwrap_or(vec![FIRST_PERSON.name]))
    }

    /// The furthest that any of them ever is from the player's eyes, in metres.
    pub fn reach(&self) -> f32 {
        self.iter().map(|camera| camera.reach).fold(0.0, f32::max)
    }

    pub fn get(&self, name: &str) -> Option<&CameraType> {
        self.iter().find(|camera| camera.name == name)
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.iter().map(|camera| camera.name).collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &CameraType> {
        self.0.iter()
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|camera| camera.name == name)
    }
}
