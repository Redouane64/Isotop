// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How things that players carry are turned in the picture.
//!
//! For the server and the physics they never turn. So each client finds this out by
//! itself, from what every snapshot says: who carries what, and where they look. As all
//! get the same, they show the same side of it.

use glam::Vec3;
use map_api::{Brush, Map};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::Duration;

/// How long it takes to turn into place, in seconds.
const EASE: f32 = 0.25;
/// Shapes that are closer than this after a turn are the same, in metres.
const SAME: f32 = 0.01;
/// As the angle between two sides that are about equally near. Clients know angles only
/// roughly, but should choose the same one.
const UNSURE: f32 = 0.02;
/// Something of more corners only fits the way the map puts it.
const MAX_CORNERS: usize = 1000;

/// All angles are around the upright axis, in radians.
#[derive(Default)]
pub(crate) struct Turning(BTreeMap<usize, Turned>);

struct Turned {
    carrier: Option<u8>,
    /// Compared to the carrier, or to the map if there is none.
    angle: f32,
    /// How much further it was turned at the last change, which fades away.
    behind: f32,
    changed: Duration,
    /// Where the carrier looked last, for when that is not known.
    yaw: f32,
}

impl Turned {
    /// Once it is in place. `yaw` is where the carrier looks.
    fn goal(&self, yaw: Option<f32>) -> f32 {
        match self.carrier {
            Some(_) => yaw.unwrap_or(self.yaw) + self.angle,
            None => self.angle,
        }
    }

    fn at(&self, now: Duration, yaw: Option<f32>) -> f32 {
        let passed = now.saturating_sub(self.changed).as_secs_f32() / EASE;
        // Begins and ends slowly.
        let left = 1.0 - passed.min(1.0);
        self.goal(yaw) + self.behind * left * left * (3.0 - 2.0 * left)
    }
}

impl Turning {
    /// How far each mover is turned that is or was carried, by its position in
    /// `Map::movers`. `yaw` says where a player is shown to look.
    pub fn at(&self, now: Duration, yaw: impl Fn(u8) -> Option<f32>) -> BTreeMap<usize, f32> {
        let turned = self.0.iter();
        turned
            .map(|(mover, turned)| (*mover, turned.at(now, turned.carrier.and_then(&yaw))))
            .collect()
    }

    /// Learns who carries what. `before` is what `at` returned just before that, and
    /// `None` if nothing was shown yet. `told` says where players looked for the server
    /// at that moment, and `yaw` is as for `at`.
    pub fn follow(
        &mut self,
        map: &Map,
        now: Duration,
        carried: &[(usize, u8)],
        before: Option<&BTreeMap<usize, f32>>,
        told: impl Fn(u8) -> Option<f32>,
        yaw: impl Fn(u8) -> Option<f32>,
    ) {
        // A server can name movers that the map doesn't have.
        let known = carried.iter().filter(|(i, _)| *i < map.movers.len());
        for (mover, _) in known {
            self.0.entry(*mover).or_insert(Turned {
                carrier: None,
                angle: 0.0,
                behind: 0.0,
                changed: now,
                yaw: 0.0,
            });
        }
        for (mover, turned) in &mut self.0 {
            let carrier = carried.iter().find(|(carried, _)| carried == mover);
            let carrier = carrier.map(|(_, by)| *by);
            if carrier != turned.carrier {
                let shown = before.map(|before| before.get(mover).copied().unwrap_or_default());
                let settled = turned.goal(turned.carrier.and_then(&told));
                turned.carrier = carrier;
                turned.angle = match carrier {
                    // The side that is nearest to the carrier stays there.
                    Some(by) => {
                        let away = settled - told(by).unwrap_or_default();
                        (away / FRAC_PI_2).round() * FRAC_PI_2
                    }
                    None => nearest_fit(map, *mover, settled),
                };
                let goal = turned.goal(carrier.and_then(&yaw));
                turned.behind = shown.map_or(0.0, |shown| short(shown - goal));
                turned.changed = now;
            }
            if let Some(yaw) = carrier.and_then(&yaw) {
                turned.yaw = yaw;
            }
        }
    }
}

/// The same angle, the short way around.
fn short(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// The nearest angle at which something looks like what others bump into, which is never
/// turned: any quarter turn for a cube, but only half a turn for a plank.
fn nearest_fit(map: &Map, mover: usize, angle: f32) -> f32 {
    let quarters = [0.0, 1.0, 2.0, 3.0].map(|quarter| quarter * FRAC_PI_2);
    let mut best = (short(angle).abs() - UNSURE, 0.0);
    for quarter in &quarters[1..] {
        let away = short(angle - quarter).abs();
        if away < best.0 && fits(map, mover, *quarter) {
            best = (away, *quarter);
        }
    }
    best.1
}

/// Whether everything solid of a mover is in the same place after a turn.
fn fits(map: &Map, mover: usize, angle: f32) -> bool {
    let Some((min, max)) = map.mover_bounds(mover) else {
        return false;
    };
    let middle = (min + max) / 2.0;
    let faces = map.solids_of(mover).flat_map(Brush::faces);
    let corners = faces.flat_map(|face| face.corners()).copied();
    let mut corners: Vec<Vec3> = corners.take(MAX_CORNERS + 1).collect();
    if corners.len() > MAX_CORNERS {
        return false;
    }
    if corners.is_empty() {
        // Then only the box around its models counts.
        let max = max.with_z(min.z);
        corners.extend([min, max, min.with_x(max.x), max.with_x(min.x)]);
    }
    corners.iter().all(|corner| {
        let turned = middle + (corner - middle).rotate_z(angle);
        corners.iter().any(|other| other.distance(turned) < SAME)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fitting(shapes: &str) -> [bool; 4] {
        let text = format!(
            "isotope-map 1
            box min -9 -9 -1 max 9 9 0 texture a
            spawn at 0 0 0
            entity pushable name thing
            {shapes}"
        );
        let map = map_text::parse(text.as_bytes()).unwrap();
        [0.0, 1.0, 2.0, 3.0].map(|quarter| fits(&map, 0, quarter * FRAC_PI_2))
    }

    #[test]
    fn only_what_is_the_same_after_a_turn_fits() {
        let thing = "texture a entity thing";
        let cube = format!("box min 3 1 0 max 3.4 1.4 0.6 {thing}");
        let plank = format!("box min 3 1 0 max 3.8 1.2 0.2 {thing}");
        // As wide as deep, but with a step on one side.
        let step = format!("{cube}\nbox min 3 1 0.6 max 3.2 1.4 0.8 {thing}");
        assert_eq!(fitting(&cube), [true; 4]);
        assert_eq!(fitting(&plank), [true, false, true, false]);
        assert_eq!(fitting(&step), [true, false, false, false]);
    }

    #[test]
    fn angles_go_the_short_way_around() {
        assert_eq!(short(0.0), 0.0);
        assert!((short(TAU - 0.1) + 0.1).abs() < 1e-5);
        assert!((short(0.1 - 3.0 * TAU) - 0.1).abs() < 1e-5);
    }
}
