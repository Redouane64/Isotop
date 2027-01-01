// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the other players will be when the server runs the next command of this one.
//!
//! That is later than what was heard of them, by a whole way to the server and back. Who
//! runs after someone would otherwise bump into where that one was, and jump ahead once the
//! server says that nobody was there.

use game_shared::TICK_SECONDS;
use game_shared::seen::Seen;
use glam::Vec3;
use physics_api::{Bounds, Physics, PlayerState, Pose};
use std::collections::VecDeque;

/// Further back than this, in seconds, the way of a player says little about where they go.
/// Over less, it is uneven, because the server runs commands when they arrive.
const LOOK_BACK: f64 = 0.07;
/// Nobody goes on for longer than this without news, in ticks.
const MAX_TICKS: u32 = 30;
/// In metres. Less than what keeps players apart from walls: whoever is inside of one would
/// hold up a lift.
const SLACK: f32 = 0.0004;
/// Above and below the feet, to find the floor.
const REACH: f32 = 0.3;

/// Another player, as last heard, and where they go.
pub struct Neighbor {
    /// On the ground only if something carries them, because just that is known.
    pub state: PlayerState,
    /// The mover that carries them.
    pub riding: Option<usize>,
    /// In metres a tick, besides what the mover does.
    by: Vec3,
    ticks: u32,
}

impl Neighbor {
    /// From the last moments of a player, oldest first. `pose` is where a mover is.
    pub fn new(track: &VecDeque<Seen>, pose: impl Fn(usize) -> Pose) -> Option<Self> {
        let last = track.back()?;
        let (position, _) = last.carried(&pose);
        let riding = last.riding.map(|(mover, _)| mover);
        let earlier = track.iter().rev().skip(1);
        // Nobody walks to where they were put.
        let mut earlier = earlier.take_while(|seen| seen.player.jumps == last.player.jumps);
        let latest = earlier.next();
        let in_time = earlier.take_while(|seen| seen.time >= last.time - LOOK_BACK);
        let before = in_time.last().or(latest);
        let by = before.map_or(Vec3::ZERO, |before| {
            let same = before.riding.map(|(mover, _)| mover) == riding;
            let seconds = (last.time - before.time) as f32;
            match same && seconds > 0.0 {
                true => (position - before.carried(&pose).0) * TICK_SECONDS / seconds,
                false => Vec3::ZERO,
            }
        });
        Some(Self {
            state: PlayerState {
                ducked: last.player.ducked,
                on_ground: riding.is_some(),
                ..PlayerState::at(position)
            },
            riding,
            by,
            ticks: 0,
        })
    }

    /// Goes on for a tick, as far as the map and `player` leave room. Not with `player` on
    /// the head: these two are shown where they were at the same moment.
    pub fn walk(&mut self, physics: &dyn Physics, player: &PlayerState) {
        let before = self.state.bounds();
        if self.by == Vec3::ZERO || self.ticks == MAX_TICKS || physics.stands_on(player, &before) {
            return;
        }
        self.ticks += 1;
        // Someone who jumps soon falls again, and someone on a slope does not.
        let feet = self.state.position + Vec3::Z * REACH;
        if self.by.z != 0.0 && physics.trace(feet, Vec3::NEG_Z * 2.0 * REACH).is_none() {
            self.by.z = 0.0;
        }
        let half = (before.max - before.min) / 2.0 - Vec3::splat(SLACK);
        let wall = physics.sweep((before.min + before.max) / 2.0, self.by, half);
        let by = self.by * wall.map_or(1.0, |wall| wall.share);
        let after = Bounds {
            min: before.min + by,
            max: before.max + by,
        };
        let me = player.bounds();
        if !after.overlaps(&me) || before.overlaps(&me) {
            self.state.position += by;
        }
    }
}
