// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::protocol::ShownMark;
use std::collections::VecDeque;
use world::World;

/// Ticks for which packets repeat a mark so packet loss doesn't drop it.
const REPEATED: u32 = 20;
/// Most recent marks kept for retransmission.
const MOST: usize = 128;

/// What marks were placed lately, oldest first.
#[derive(Default)]
pub struct Marks(VecDeque<ShownMark>);

impl Marks {
    /// Call once after every step of the world.
    pub fn step(&mut self, tick: u32, world: &World) {
        let is_old = |shown: &mut ShownMark| tick.wrapping_sub(shown.tick) >= REPEATED;
        while self.0.pop_front_if(is_old).is_some() {}
        for (mark, number) in world.marks().iter().zip(0..) {
            if self.0.len() == MOST {
                self.0.pop_front();
            }
            self.0.push_back(ShownMark {
                tick,
                number,
                mark: mark.clone(),
            });
        }
    }

    /// What to tell everyone.
    pub fn news(&mut self) -> &[ShownMark] {
        self.0.make_contiguous()
    }
}
