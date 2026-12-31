// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::protocol::Played;
use glam::Vec3;
use std::collections::VecDeque;
use world::{MAX_SOUNDS, PlayerId, Sound, World};

/// Ticks for which packets repeat that something can be heard.
pub const REPEATED: u32 = 20;
/// Packets with sounds for one player at once. It is enough for the first sounds of
/// everyone in a full game.
const MAX_PACKETS: usize = 4;

/// What players could hear lately, newest first, and with which command a player caused
/// it.
#[derive(Default)]
pub struct Sounds(VecDeque<(Played, Option<(PlayerId, u32)>)>);

impl Sounds {
    /// Call it once after every step of the world.
    pub fn step(&mut self, tick: u32, world: &World) {
        let is_old = |(played, _): &mut (Played, _)| tick.wrapping_sub(played.tick) >= REPEATED;
        while self.0.pop_back_if(is_old).is_some() {}
        for (number, sound) in world.sounds().iter().enumerate() {
            self.push(tick, number as u8, sound.clone(), None);
        }
    }

    /// Something that a player caused with a command, in the tick of the last step.
    pub fn add(&mut self, tick: u32, by: (PlayerId, u32), sound: Sound) {
        let same = self.0.iter().take_while(|(played, _)| played.tick == tick);
        // Nobody could tell more of them apart, or hear them.
        if let Ok(number) = same.count().try_into() {
            self.push(tick, number, sound, Some(by));
        }
    }

    fn push(&mut self, tick: u32, number: u8, sound: Sound, by: Option<(PlayerId, u32)>) {
        let played = Played {
            tick,
            number,
            command: None,
            sound,
        };
        self.0.push_front((played, by));
    }

    /// What to tell a player with their ears here, newest first. It can need several
    /// packets of [`MAX_SOUNDS`].
    pub fn heard_by(&self, id: PlayerId, ears: Vec3) -> Vec<Played> {
        let near = |(played, _): &&(Played, _)| {
            let sound = &played.sound;
            sound.place().distance(ears) < sound.range()
        };
        let near = self.0.iter().filter(near).take(MAX_PACKETS * MAX_SOUNDS);
        let told = near.map(|(played, by)| Played {
            command: by.filter(|(player, _)| *player == id).map(|(_, n)| n),
            ..played.clone()
        });
        told.collect()
    }
}
