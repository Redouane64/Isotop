// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which players see each other. A client learns nothing about the others, so that a
//! changed one can't show them through walls.
//!
//! Being wrong in one direction only costs secrecy, but in the other one, players would
//! suddenly appear. So all of this counts more as seen than is.

use game_shared::seen::Seen;
use game_shared::{Figure, Limp, TICKS_PER_SECOND};
use glam::Vec3;
use map_visibility::Visibility;
use physics_api::{Bounds, PlayerState, carried_reach};
use std::collections::BTreeMap;
use world::PlayerId;

/// How far ahead players are shown to each other, in seconds. In this time, a snapshot
/// reaches the client, which also shows others a moment late.
const LEAD: f32 = 0.3;
pub const LEAD_TICKS: u32 = (LEAD * TICKS_PER_SECOND as f32) as u32;
/// Whoever was seen stays so for this many ticks, or they would flicker at a corner.
const HOLD: u32 = TICKS_PER_SECOND / 2;

/// How far the eyes of a body can be from its middle, in metres.
const HEAD: f32 = 1.2;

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
    /// The same for a view that is somewhere else.
    camera: Option<Bounds>,
    /// The same for all that others see of the player.
    body: Bounds,
    /// The lowest that the feet can be soon.
    feet: f32,
}

impl Someone {
    /// `velocity` is how fast the player really moved, also with a lift. `carried` is the
    /// place of a thing that the player carries. `has_appeared` is for someone who was
    /// somewhere else a moment ago, and what they carry may still be there.
    pub fn new(
        id: PlayerId,
        state: &PlayerState,
        velocity: Vec3,
        has_item: bool,
        carried: Option<Bounds>,
        has_appeared: bool,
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
        let eyes = Bounds {
            min: eyes[0].min(eyes[1]),
            max: eyes[0].max(eyes[1]),
        };
        // Turning around takes no time either.
        let carried = carried.map(|now| {
            let reach = carried_reach((now.max - now.min) / 2.0);
            let anywhere = Bounds {
                min: eyes.min - reach,
                max: eyes.max + reach,
            };
            match has_appeared {
                true => anywhere,
                false => around(now, anywhere),
            }
        });
        let more = if has_item { Figure::ITEM_REACH } else { 0.0 };
        let body = Bounds {
            min: state.position + Figure::REACH.0 - more,
            max: state.position + Figure::REACH.1 + more,
        };
        Self {
            id,
            eye: state.eye(),
            eyes: soon(eyes),
            camera: None,
            body: soon(carried.into_iter().fold(body, around)),
            feet: soon(state.bounds()).min.z,
        }
    }

    /// Their body lies, with its middle here. Their view may come from any part of it.
    pub fn lying(self, middle: Option<Vec3>, velocity: Vec3) -> Self {
        let Some(middle) = middle else { return self };
        let around_it = |reach: f32| {
            let soon = [middle, middle + velocity * LEAD];
            let [a, b] = soon.map(|at| Bounds {
                min: at - reach,
                max: at + reach,
            });
            around(a, b)
        };
        Self {
            eyes: around(self.eyes, around_it(HEAD)),
            body: around(self.body, around_it(Limp::REACH)),
            ..self
        }
    }

    /// Their view can also be anywhere in this box. They still see from their eyes, as
    /// for a moment after that ends.
    pub fn looking_from(self, camera: Option<Bounds>) -> Self {
        Self { camera, ..self }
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

    /// Nobody sees this player any more, nor the other way, until they do again.
    pub fn forget(&mut self, id: PlayerId) {
        self.seen.retain(|(a, b), _| ![*a, *b].contains(&id));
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
            let from_camera = viewer.camera.map(|Bounds { min, max }| {
                (self.visibility).seen_around((min + max) / 2.0, min, max)
            });
            for (place, other) in players.iter().enumerate() {
                let Some(other) = other.as_ref().filter(|other| other.id != viewer.id) else {
                    continue;
                };
                let Bounds { mut min, max } = other.body;
                // Legs reach into the floor, but not through it. Below the map, someone
                // could be seen past the edge of a floor, so that would hide nobody.
                min.z = min.z.max(self.visibility.lowest().min(other.feet));
                let pair = (viewer.id, other.id);
                let mut areas = from_camera.iter().chain([&areas]);
                if areas.any(|areas| self.visibility.shows_box(areas, min, max)) {
                    self.seen.insert(pair, tick);
                }
                *mask |= u32::from(self.seen.contains_key(&pair)) << place;
            }
        }
        masks
    }
}

/// Whether the game put the player somewhere else between the last two snapshots.
pub fn has_appeared<'a>(mut track: impl DoubleEndedIterator<Item = &'a Seen>) -> bool {
    let (last, before) = (track.next_back(), track.next_back());
    let jumps = |seen: Option<&Seen>| seen.map(|seen| seen.player.jumps);
    before.is_some() && jumps(last) != jumps(before)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Two closed rooms on a thin floor, which doesn't reach below all of the map.
    const ROOMS: &str = "isotope-map 1
box min -1 -1 -0.25 max 15 5 0 texture a
box min -1 -1 4 max 15 5 5 texture a
box min -1 -1 0 max 0 5 4 texture a
box min 14 -1 0 max 15 5 4 texture a
box min 0 -1 0 max 14 0 4 texture a
box min 0 4 0 max 14 5 4 texture a
box min 6.5 0 0 max 7.5 4 4 texture a
box min 14 5 -0.25 max 15 9 5 texture a
";

    /// Whether someone in the first room sees a player here, who moves like this and may
    /// carry something.
    fn sees(map: &str, place: Vec3, velocity: Vec3, carried: Option<Bounds>) -> bool {
        let spawns = "spawn at 2 2 0\nspawn at 12 2 0\n";
        let map = map_text::parse(format!("{map}{spawns}").as_bytes()).unwrap();
        let mut sightlines = Sightlines::new(Visibility::new(&map, &[]), 0.0);
        let someone = |id, place, velocity, carried| {
            let state = PlayerState::at(place);
            let id = PlayerId::from_bits(id);
            Some(Someone::new(id, &state, velocity, false, carried, false))
        };
        let viewer = someone(1, Vec3::new(2.0, 2.0, 0.0), Vec3::ZERO, None);
        let other = someone(2, place, velocity, carried);
        sightlines.find(2, &[viewer, other])[0] != 0
    }

    #[test]
    fn a_thin_floor_hides_as_well_as_a_thick_one() {
        let place = Vec3::new(12.0, 2.0, 0.0);
        assert!(!sees(ROOMS, place, Vec3::ZERO, None));
        // Whoever is or soon gets below the floor could be seen past its edge.
        assert!(sees(ROOMS, place - Vec3::Z * 0.3, Vec3::ZERO, None));
        assert!(sees(ROOMS, place, Vec3::NEG_Z * 2.0, None));
    }

    #[test]
    fn nobody_sees_where_a_player_went_at_once() {
        let spawns = "spawn at 2 2 0\nspawn at 12 2 0\n";
        let map = map_text::parse(format!("{ROOMS}{spawns}").as_bytes()).unwrap();
        let mut sightlines = Sightlines::new(Visibility::new(&map, &[]), 0.0);
        let someone = |id, x, carried, has_appeared| {
            let state = PlayerState::at(Vec3::new(x, 2.0, 0.0));
            let id = PlayerId::from_bits(id);
            Some(Someone::new(
                id,
                &state,
                Vec3::ZERO,
                false,
                carried,
                has_appeared,
            ))
        };
        let near = [someone(1, 2.0, None, false), someone(2, 4.0, None, false)];
        assert_eq!(sightlines.find(2, &near), [2, 1]);
        // What the second one carries is still in the first room.
        let left = Bounds {
            min: Vec3::new(4.5, 1.5, 0.5),
            max: Vec3::new(5.5, 2.5, 1.5),
        };
        let far = [
            someone(1, 2.0, None, false),
            someone(2, 12.0, Some(left), true),
        ];
        sightlines.forget(PlayerId::from_bits(2));
        assert_eq!(sightlines.find(4, &far), [0, 0]);
    }

    #[test]
    fn what_someone_carries_can_come_around_a_corner_at_once() {
        // The areas meet in the middle of the wall, at 7. The player looks away from it.
        let place = Vec3::new(8.6, 2.0, 0.0);
        let middle = place + Vec3::new(0.9, 0.0, 1.0);
        let crate_behind = Bounds {
            min: middle - 0.4,
            max: middle + 0.4,
        };
        assert!(!sees(ROOMS, place, Vec3::ZERO, None));
        assert!(!sees(ROOMS, place, Vec3::ZERO, Some(crate_behind)));
        let near = Vec3::X * 0.5;
        let crate_behind = Bounds {
            min: crate_behind.min - near,
            max: crate_behind.max - near,
        };
        assert!(!sees(ROOMS, place - near, Vec3::ZERO, None));
        assert!(sees(ROOMS, place - near, Vec3::ZERO, Some(crate_behind)));
    }
}
