// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sounds::REPEATED;
use game_shared::protocol::{MAX_EFFECTS, Shown};
use std::collections::VecDeque;
use world::{PlayerId, World};

/// What entities have shown to players lately, and to which one if not to all.
/// The newest is first.
#[derive(Default)]
pub struct Effects(VecDeque<(Shown, Option<PlayerId>)>);

impl Effects {
    /// Call it once after every step of the world.
    pub fn step(&mut self, tick: u32, world: &World) {
        let is_old = |(shown, _): &mut (Shown, _)| tick.wrapping_sub(shown.tick) >= REPEATED;
        while self.0.pop_back_if(is_old).is_some() {}
        for (number, (effect, player)) in world.effects().iter().enumerate() {
            let shown = Shown {
                tick,
                number: number as u8,
                effect: effect.clone(),
            };
            self.0.push_front((shown, *player));
        }
    }

    /// What to tell this player, in the order in which it began.
    pub fn shown_to(&self, id: PlayerId) -> Vec<Shown> {
        let theirs = self.0.iter();
        let theirs = theirs.filter(|(_, player)| player.is_none_or(|player| player == id));
        let theirs = theirs.take(MAX_EFFECTS).map(|(shown, _)| shown.clone());
        let mut theirs: Vec<Shown> = theirs.collect();
        theirs.reverse();
        theirs
    }
}
