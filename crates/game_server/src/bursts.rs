// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::protocol::ShownBurst;
use std::collections::VecDeque;
use world::World;

/// Ticks for which packets repeat a burst. As with what flies, more would hardly help.
const REPEATED: u32 = 10;
/// As many as are seen at once.
const MOST: usize = world::MAX_BURSTS;

/// What has burst lately, oldest first. When there are too many, only the newest.
#[derive(Default)]
pub struct Bursts(VecDeque<ShownBurst>);

impl Bursts {
    /// Call it once after every step of the world.
    pub fn step(&mut self, tick: u32, world: &World) {
        let is_old = |shown: &mut ShownBurst| tick.wrapping_sub(shown.tick) >= REPEATED;
        while self.0.pop_front_if(is_old).is_some() {}
        for (burst, number) in world.bursts().iter().zip(0..) {
            if self.0.len() == MOST {
                self.0.pop_front();
            }
            self.0.push_back(ShownBurst {
                tick,
                number,
                burst: *burst,
            });
        }
    }

    /// What to tell everyone.
    pub fn news(&mut self) -> &[ShownBurst] {
        self.0.make_contiguous()
    }
}
