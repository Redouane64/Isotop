// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Axes, Placement};
use glam::Vec3;
use physics_api::{Contact, Physics};

/// Nothing further away than this can be aimed at, in metres.
const FAR: f32 = 1000.0;

/// What is under the crosshair, and which way it is from the player's eyes.
///
/// The way can be blocked for the player although the camera sees past what is
/// in between. So whatever a player uses or shoots has to be found from the
/// eyes in the direction of `yaw` and `pitch`, never from the camera. The server
/// does that for the use key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub point: Vec3,
    /// The surface at `point`. `None` if there is nothing for a long way.
    pub contact: Option<Contact>,
    /// From the eyes to `point`, as in `physics_api::Command`.
    pub yaw: f32,
    pub pitch: f32,
}

/// Works for any camera, for the use key and for weapons. The crosshair is in
/// the middle of the picture.
pub fn aim(camera: &Placement, eye: Vec3, physics: &dyn Physics) -> Aim {
    let forward = Axes::new(camera.yaw, camera.pitch).forward;
    // What is beside or behind the player is not what they mean, even if it is
    // in front of the camera.
    let level = (eye - camera.position).dot(forward).max(0.0);
    let from = camera.position + forward * level;
    let contact = physics.trace(from, forward * FAR);
    let point = from + forward * FAR * contact.map_or(1.0, |contact| contact.share);
    let way = (point - eye).try_normalize().unwrap_or(forward);
    Aim {
        point,
        contact,
        yaw: way.y.atan2(way.x),
        pitch: way.z.clamp(-1.0, 1.0).asin(),
    }
}
