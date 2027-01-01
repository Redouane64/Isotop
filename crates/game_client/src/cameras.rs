// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use camera_api::{Aim, CameraMode, CameraType, Cameras, Placement, Player};
use glam::Vec3;
use physics_api::Physics;
use std::time::Duration;

struct Last {
    at: Duration,
    placement: Placement,
    /// It was at the player's eyes and looked where they do.
    is_at_eyes: bool,
}

/// The camera that the player has chosen, among those that the game allows.
pub struct Chosen {
    types: Vec<CameraType>,
    current: usize,
    mode: Box<dyn CameraMode>,
    last: Option<Last>,
}

impl Chosen {
    /// Starts with the first one.
    pub fn new(cameras: &Cameras) -> Self {
        let types: Vec<_> = cameras.iter().copied().collect();
        Self {
            mode: (types[0].create)(),
            types,
            current: 0,
            last: None,
        }
    }

    pub fn name(&self) -> &'static str {
        self.types[self.current].name
    }

    pub fn next(&mut self) {
        if self.types.len() > 1 {
            self.current = (self.current + 1) % self.types.len();
            self.mode = (self.types[self.current].create)();
            tracing::info!(camera = self.name(), "camera chosen");
        }
    }

    /// The same one, in another game.
    pub fn restart(&mut self) {
        self.mode = (self.types[self.current].create)();
        self.last = None;
    }

    /// Call it for every picture.
    pub fn place(&mut self, player: &Player, physics: &dyn Physics, now: Duration) -> Placement {
        let since = self.last.as_ref().map_or(now, |last| last.at);
        let seconds = now.saturating_sub(since).as_secs_f32();
        let placement = self.mode.place(player, physics, seconds);
        self.last = Some(Last {
            at: now,
            placement,
            is_at_eyes: (placement.position, placement.yaw, placement.pitch)
                == (player.eye, player.yaw, player.pitch),
        });
        placement
    }

    /// The same for a view that the game puts somewhere else.
    pub fn stand_at(
        &mut self,
        at: Vec3,
        [yaw, pitch]: [f32; 2],
        now: Duration,
        shows_player: bool,
    ) -> Placement {
        let placement = Placement {
            position: at,
            yaw,
            pitch,
            shows_player,
        };
        self.last = Some(Last {
            at: now,
            placement,
            is_at_eyes: false,
        });
        placement
    }

    /// Where the camera of the last picture was.
    pub fn last(&self) -> Option<&Placement> {
        self.last.as_ref().map(|last| &last.placement)
    }

    /// Where a player with their eyes at `eye` has to look to see what was under
    /// the crosshair in the last picture. `None` if the camera was at their eyes,
    /// and so they look there already.
    pub fn aim(&self, eye: Vec3, physics: &dyn Physics) -> Option<Aim> {
        let last = self.last.as_ref().filter(|last| !last.is_at_eyes)?;
        Some(camera_api::aim(&last.placement, eye, physics))
    }
}
