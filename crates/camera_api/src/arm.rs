// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use physics_api::Physics;

/// Half the size of the box around a camera that stays free of walls. The
/// corners of a wide picture start up to 14 cm from the camera, and what is
/// closer than that is cut open.
pub const CAMERA_HALF: f32 = 0.15;
/// How fast the arm gets shorter and longer: larger is faster.
const IN: f32 = 20.0;
const OUT: f32 = 5.0;
/// How far to the sides the arm looks for corners, in radians.
const SPREAD: f32 = 0.35;
/// How often it looks between there and the middle.
const PROBES: usize = 4;
/// Metres a second that the arm may need to get shorter. It looks as far into
/// the future as getting out of the way takes at this speed.
const PACE: f32 = 4.0;
/// How often it looks between now and then.
const MOMENTS: usize = 12;
/// How fast the arm learns how the player moves and turns.
const LEARN: f32 = 60.0;
/// Whoever is faster than this, in metres a second, was moved by the game.
const MAX_SPEED: f32 = 20.0;

/// Holds a camera away from a point, as far as walls allow. It gets shorter at
/// once if a wall is in the way, and longer again slowly.
///
/// A corner that suddenly is in the way would still make the picture jump. So
/// the arm gets shorter before that: it looks where it will be soon if the player
/// goes on like this, and a little to its sides, for those who do not. Who turns
/// around in the middle of a run can still surprise it.
#[derive(Default)]
pub struct Arm {
    /// `None` until the first use, which has nothing to ease from.
    last: Option<Last>,
}

struct Last {
    from: Vec3,
    way: Vec3,
    length: f32,
    /// How much `from` and `way` change in a second.
    speed: Vec3,
    turn: Vec3,
}

impl Arm {
    /// Where a camera ends up that wants to be at `from + by`. `from` must be
    /// free of walls, as the eyes of a player are.
    pub fn reach(&mut self, physics: &dyn Physics, from: Vec3, by: Vec3, seconds: f32) -> Vec3 {
        let wanted = by.length();
        let Some(way) = by.try_normalize() else {
            return from;
        };
        // The share of a way that is free.
        let free = |from: Vec3, by: Vec3| {
            let hit = physics.sweep(from, by, Vec3::splat(CAMERA_HALF));
            hit.map_or(1.0, |contact| contact.share)
        };
        let most = free(from, by) * wanted;
        let mut calm = most.min(beside(way, wanted, |way| free(from, way * wanted) * wanted));

        let (mut speed, mut turn) = (Vec3::ZERO, Vec3::ZERO);
        let mut length = calm;
        if let Some(last) = self.last.as_ref().filter(|_| seconds > 0.0) {
            let moved = ((from - last.from) / seconds).clamp_length_max(MAX_SPEED);
            speed = last.speed.lerp(moved, eased(LEARN, seconds));
            turn = (last.turn).lerp((way - last.way) / seconds, eased(LEARN, seconds));
            for i in 1..=MOMENTS {
                let share = i as f32 / MOMENTS as f32;
                let time = share * wanted / PACE;
                // No player goes through walls.
                let then = from + speed * time * free(from, speed * time);
                let way = (way + turn * time).normalize_or(way);
                calm = calm.min((free(then, way * wanted) + share) * wanted);
            }
            let pace = if calm < last.length { IN } else { OUT };
            length = last.length + (calm - last.length) * eased(pace, seconds);
        }
        let length = length.min(most);
        self.last = Some(Last {
            from,
            way,
            length,
            speed,
            turn,
        });
        from + way * length
    }
}

/// The share of a change that is done after some time.
fn eased(pace: f32, seconds: f32) -> f32 {
    1.0 - (-pace * seconds).exp()
}

/// How long the arm can be for what is beside it. That matters less the further
/// it is to the side. `free` says how far it is to a wall in a direction.
fn beside(way: Vec3, wanted: f32, free: impl Fn(Vec3) -> f32) -> f32 {
    let side = way.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
    let up = side.cross(way);
    let mut shortest = wanted;
    for i in 1..=PROBES {
        let share = i as f32 / PROBES as f32;
        let (sin, cos) = (share * SPREAD).sin_cos();
        for aside in [side, -side, up, -up] {
            shortest = shortest.min(free(way * cos + aside * sin) + share * wanted);
        }
    }
    shortest
}
