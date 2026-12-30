// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use camera_api::{CameraMode, CameraType, Cameras, Placement, Player};
use physics_api::Physics;
use std::time::Duration;

/// The camera that the player has chosen, among those that the game allows.
pub struct Chosen {
    types: Vec<CameraType>,
    current: usize,
    mode: Box<dyn CameraMode>,
    /// When it was placed last, and where.
    last: Option<(Duration, Placement)>,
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

    /// Call it for every picture.
    pub fn place(&mut self, player: &Player, physics: &dyn Physics, now: Duration) -> Placement {
        let since = self.last.map_or(now, |(last, _)| last);
        let seconds = now.saturating_sub(since).as_secs_f32();
        let placement = self.mode.place(player, physics, seconds);
        self.last = Some((now, placement));
        placement
    }

    /// Where the camera of the last picture was.
    pub fn last(&self) -> Option<&Placement> {
        self.last.as_ref().map(|(_, placement)| placement)
    }
}
