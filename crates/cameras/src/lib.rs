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
    create: || Box::<Follow>::default(),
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
        registry.slot::<Cameras>().add(FOLLOW)?;
        Ok(())
    }
}

/// In metres. The middle of the picture passes this far above the eyes.
const ABOVE: f32 = 0.45;
const BEHIND: f32 = 3.0;

#[derive(Default)]
struct Follow {
    up: Arm,
    back: Arm,
}

impl CameraMode for Follow {
    fn place(&mut self, player: &Player, physics: &dyn Physics, seconds: f32) -> Placement {
        let axes = Axes::new(player.yaw, player.pitch);
        let above = axes.up * ABOVE;
        let above = self.up.reach(physics, player.eye, above, seconds);
        let behind = axes.forward * -BEHIND;
        let position = self.back.reach(physics, above, behind, seconds);
        Placement {
            position,
            yaw: player.yaw,
            pitch: player.pitch,
            shows_player: !player.is_too_close(position),
        }
    }
}
