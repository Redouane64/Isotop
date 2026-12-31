// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::protocol::Played;
use glam::Vec3;
use std::collections::VecDeque;
use world::{MAX_SOUNDS, Sound, World};

/// Ticks for which packets repeat that something can be heard.
pub const REPEATED: u32 = 20;

/// What entities have let players hear lately, newest first.
#[derive(Default)]
pub struct Sounds(VecDeque<Played>);

impl Sounds {
    /// Call it once after every step of the world.
    pub fn step(&mut self, tick: u32, world: &World) {
        let is_old = |played: &mut Played| tick.wrapping_sub(played.tick) >= REPEATED;
        while self.0.pop_back_if(is_old).is_some() {}
        for (number, sound) in world.sounds().iter().enumerate() {
            self.0.push_front(Played {
                tick,
                number: number as u8,
                sound: sound.clone(),
            });
        }
    }

    /// Something that the world did not start, in the tick of the last step.
    pub fn add(&mut self, tick: u32, sound: Sound) {
        let same = self.0.iter().take_while(|played| played.tick == tick);
        let number = same.count() as u8;
        self.0.push_front(Played {
            tick,
            number,
            sound,
        });
    }

    /// What to tell someone with their ears here.
    pub fn heard_at(&self, ears: Vec3) -> Vec<Played> {
        let near = |played: &&Played| {
            let sound = &played.sound;
            sound.place().distance(ears) < sound.range()
        };
        let near = self.0.iter().filter(near).take(MAX_SOUNDS);
        near.cloned().collect()
    }
}
