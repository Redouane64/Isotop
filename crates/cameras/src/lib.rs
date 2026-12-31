// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Cameras that show the player from outside. The view through the player's own
//! eyes is `camera_api::FIRST_PERSON`.

use camera_api::{Arm, Axes, CameraMode, CameraType, Cameras, Placement, Player};
use modules::{Info, Module, Provides, RegisterError, Registry};
use physics_api::Physics;

/// Behind the player, and high enough to see over the head.
pub const FOLLOW: CameraType = CameraType {
    name: "follow",
    // The length of the way in `Place`, rounded up.
    reach: 3.04,
    create: || {
        Box::new(Behind::new(Place {
            right: 0.0,
            above: 0.45,
            behind: 3.0,
        }))
    },
};

/// Close behind the right shoulder.
pub const SHOULDER: CameraType = CameraType {
    name: "shoulder",
    reach: 1.7,
    create: || {
        Box::new(Behind::new(Place {
            right: 0.55,
            above: 0.1,
            behind: 1.6,
        }))
    },
};

pub struct CamerasModule;

impl Module for CamerasModule {
    fn info(&self) -> Info {
        Info {
            name: "cameras",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("cameras")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let cameras = registry.slot::<Cameras>();
        cameras.add(FOLLOW)?;
        cameras.add(SHOULDER)?;
        Ok(())
    }
}

/// How a camera stands behind the player, in metres.
struct Place {
    /// How far from the eyes the middle of the picture passes, so that the
    /// player's head does not hide what is there.
    right: f32,
    above: f32,
    behind: f32,
}

/// Kept free beside the place next to the eyes, or looking a little to the other
/// side would already bring the way back into the wall.
const MARGIN: f32 = 0.08;
/// How fast the camera goes to the side and back: larger is faster.
const PACE: f32 = 10.0;

struct Behind {
    place: Place,
    aside: Arm,
    /// The ways back from beside the eyes, from the eyes, and from the place in
    /// between that the camera takes.
    outer: Arm,
    inner: Arm,
    back: Arm,
    /// Where that place is, from the eyes at 0 to beside them at 1. `None` until
    /// the first picture.
    share: Option<f32>,
}

impl Behind {
    fn new(place: Place) -> Self {
        Self {
            place,
            aside: Arm::default(),
            outer: Arm::default(),
            inner: Arm::default(),
            back: Arm::default(),
            share: None,
        }
    }
}

impl CameraMode for Behind {
    fn place(&mut self, player: &Player, physics: &dyn Physics, seconds: f32) -> Placement {
        let Player {
            eye, yaw, pitch, ..
        } = *player;
        let axes = Axes::new(yaw, pitch);
        let back = axes.forward * -self.place.behind;
        // First to the side and then back, so that nothing comes between the
        // camera and what it looks at beside the player.
        let aside = axes.right * self.place.right + axes.up * self.place.above;
        let margin = aside.normalize_or_zero() * MARGIN;
        let beside = self.aside.reach(physics, eye, aside + margin, seconds) - margin;
        let beside = if (beside - eye).dot(aside) > 0.0 {
            beside
        } else {
            eye
        };
        // Close to a wall or under a low ceiling, there may be more room behind
        // the eyes.
        let outer = self.outer.reach(physics, beside, back, seconds);
        let inner = self.inner.reach(physics, eye, back, seconds);
        let room = outer.distance(beside) / inner.distance(eye).max(0.01);
        let wanted = room.min(1.0);
        let share = self.share.map_or(wanted, |last| {
            last + (wanted - last) * (1.0 - (-PACE * seconds).exp())
        });
        self.share = Some(share);
        let start = eye.lerp(beside, share);
        let position = self.back.reach(physics, start, back, seconds);
        Placement {
            position,
            yaw,
            pitch,
            shows_player: !player.is_too_close(position),
        }
    }
}
