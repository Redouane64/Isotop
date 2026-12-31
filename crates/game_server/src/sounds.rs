// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::protocol::Played;
use glam::Vec3;
use std::collections::VecDeque;
use world::{PlayerId, Sound, World};

/// Ticks for which packets repeat that something can be heard.
pub const REPEATED: u32 = 20;
/// The newest that a player could hear, of which their share of data decides which they are
/// told.
const MOST: usize = 256;

/// A sound that a player could hear.
#[derive(Clone, Copy)]
pub struct Heard<'a> {
    pub played: &'a Played,
    /// As in `Played`, for this player.
    pub command: Option<u32>,
    /// From their ears, where 1 is as far as it is heard.
    pub distance: f32,
}

impl Heard<'_> {
    pub fn to_played(self) -> Played {
        Played {
            command: self.command,
            ..self.played.clone()
        }
    }
}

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

    /// What a player with their ears here can hear, newest first.
    pub fn heard_by(&self, id: PlayerId, ears: Vec3) -> impl Iterator<Item = Heard<'_>> {
        let heard = self.0.iter().map(move |(played, by)| Heard {
            played,
            command: by.filter(|(player, _)| *player == id).map(|(_, n)| n),
            distance: played.sound.place().distance(ears) / played.sound.range(),
        });
        heard.filter(|heard| heard.distance < 1.0).take(MOST)
    }
}
