// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which players see each other. A client learns nothing about the others, so that a
//! changed one can't show them through walls.
//!
//! Being wrong in one direction only costs secrecy, but in the other one, players would
//! suddenly appear. So all of this counts more as seen than is.

use game_shared::seen::Seen;
use game_shared::{Figure, TICKS_PER_SECOND};
use glam::Vec3;
use map_visibility::Visibility;
use physics_api::{Bounds, PlayerState};
use std::collections::BTreeMap;
use world::PlayerId;

/// How far ahead players are shown to each other, in seconds. In this time, a snapshot
/// reaches the client, which also shows others a moment late.
const LEAD: f32 = 0.3;
/// Whoever was seen stays so for this many ticks, or they would flicker at a corner.
const HOLD: u32 = TICKS_PER_SECOND / 2;

pub struct Sightlines {
    visibility: Visibility,
    /// How far the camera of a player can be from their eyes, in metres.
    reach: f32,
    /// The tick at which the first one last saw the second one. Nobody gets the id of
    /// someone who left, so this never belongs to the wrong player.
    seen: BTreeMap<(PlayerId, PlayerId), u32>,
}

/// What matters here of a player.
pub struct Someone {
    id: PlayerId,
    eye: Vec3,
    /// Around everywhere the eyes can be soon.
    eyes: Bounds,
    /// The same for all that others see of the player.
    body: Bounds,
}

impl Someone {
    /// `velocity` is how fast the player really moved, also with a lift. `carried` is the
    /// place of a thing that the player carries.
    pub fn new(
        id: PlayerId,
        state: &PlayerState,
        velocity: Vec3,
        has_item: bool,
        carried: Option<Bounds>,
    ) -> Self {
        let soon = |bounds: Bounds| {
            let ways = [state.velocity, velocity].map(|velocity| velocity * LEAD);
            let moved = ways.map(|way| Bounds {
                min: bounds.min + way,
                max: bounds.max + way,
            });
            moved.into_iter().fold(bounds, around)
        };
        // Ducking takes no time.
        let eyes = [false, true].map(|ducked| PlayerState { ducked, ..*state }.eye());
        let more = if has_item { Figure::ITEM_REACH } else { 0.0 };
        let body = Bounds {
            min: state.position + Figure::REACH.0 - more,
            max: state.position + Figure::REACH.1 + more,
        };
        Self {
            id,
            eye: state.eye(),
            eyes: soon(Bounds {
                min: eyes[0].min(eyes[1]),
                max: eyes[0].max(eyes[1]),
            }),
            body: soon(carried.into_iter().fold(body, around)),
        }
    }
}

impl Sightlines {
    pub fn new(visibility: Visibility, reach: f32) -> Self {
        Self {
            visibility,
            reach,
            seen: BTreeMap::new(),
        }
    }

    /// Whom each of these sees at this tick, with a bit for each place in the list.
    pub fn find(&mut self, tick: u32, players: &[Option<Someone>]) -> Vec<u32> {
        self.seen.retain(|_, last| tick.wrapping_sub(*last) <= HOLD);
        let mut masks = vec![0; players.len()];
        for (viewer, mask) in players.iter().zip(&mut masks) {
            let Some(viewer) = viewer else { continue };
            let Bounds { min, max } = viewer.eyes;
            let areas =
                (self.visibility).seen_around(viewer.eye, min - self.reach, max + self.reach);
            for (place, other) in players.iter().enumerate() {
                let Some(other) = other.as_ref().filter(|other| other.id != viewer.id) else {
                    continue;
                };
                let Bounds { min, max } = other.body;
                let pair = (viewer.id, other.id);
                if self.visibility.shows_box(&areas, min, max) {
                    self.seen.insert(pair, tick);
                }
                *mask |= u32::from(self.seen.contains_key(&pair)) << place;
            }
        }
        masks
    }
}

/// How fast a player moved between the last two snapshots, unless the game put them
/// somewhere else.
pub fn velocity<'a>(mut track: impl DoubleEndedIterator<Item = &'a Seen>) -> Vec3 {
    let (Some(last), Some(before)) = (track.next_back(), track.next_back()) else {
        return Vec3::ZERO;
    };
    if last.player.jumps != before.player.jumps {
        return Vec3::ZERO;
    }
    (last.player.position - before.player.position) / (last.time - before.time) as f32
}

fn around(a: Bounds, b: Bounds) -> Bounds {
    Bounds {
        min: a.min.min(b.min),
        max: a.max.max(b.max),
    }
}
