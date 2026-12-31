// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The camera of the window, which flies through walls.

use glam::{DVec3, Vec3};
use map_api::Map;
use platform_api::Key;
use project::{LastView, MapPath};
use std::collections::HashSet;
use std::f32::consts::TAU;
use std::time::Duration;

/// The lowest and the highest corner of a box.
pub type Bounds = (Vec3, Vec3);

/// Radians for each pixel.
const TURN: f32 = 0.003;
const MAX_PITCH: f32 = 1.55;
/// Metres per second.
const SPEED: f32 = 6.0;
const FAST: f32 = 24.0;

#[derive(Default)]
pub struct Look {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// While the mouse turns the camera.
    pub is_on: bool,
}

fn forward(yaw: f32, pitch: f32) -> Vec3 {
    let level = Vec3::new(yaw.cos(), yaw.sin(), 0.0) * pitch.cos();
    level + Vec3::Z * pitch.sin()
}

impl Look {
    pub fn from(eye: Vec3, yaw: f32) -> Self {
        Self {
            eye,
            yaw,
            ..Self::default()
        }
    }

    pub fn again(view: &LastView) -> Self {
        Self {
            eye: DVec3::new(view.x, view.y, view.z).as_vec3(),
            yaw: view.yaw as f32,
            pitch: (view.pitch as f32).clamp(-MAX_PITCH, MAX_PITCH),
            is_on: false,
        }
    }

    pub fn to_keep(&self, map: MapPath) -> LastView {
        let DVec3 { x, y, z } = self.eye.as_dvec3();
        LastView {
            map,
            x,
            y,
            z,
            yaw: self.yaw.rem_euclid(TAU).into(),
            pitch: self.pitch.into(),
        }
    }

    pub fn turn(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw - dx * TURN).rem_euclid(TAU);
        self.pitch = (self.pitch - dy * TURN).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Leaves what is not given as it is. The angles are in degrees.
    pub fn put(&mut self, eye: Option<[f64; 3]>, facing: Option<f64>, pitch: Option<f64>) {
        self.eye = eye.map_or(self.eye, |eye| DVec3::from(eye).as_vec3());
        let radians = |degrees: f64| degrees.to_radians() as f32;
        self.yaw = facing.map_or(self.yaw, |yaw| radians(yaw).rem_euclid(TAU));
        let pitch = pitch.map_or(self.pitch, radians);
        self.pitch = pitch.clamp(-MAX_PITCH, MAX_PITCH);
    }

    pub fn fly(&mut self, held: &HashSet<Key>, passed: Duration) {
        let axis = |plus, minus| {
            let is_held = |letter| f32::from(u8::from(held.contains(&Key::Letter(letter))));
            is_held(plus) - is_held(minus)
        };
        let right = Vec3::new(self.yaw.sin(), -self.yaw.cos(), 0.0);
        let way =
            self.forward() * axis('W', 'S') + right * axis('D', 'A') + Vec3::Z * axis('E', 'Q');
        let speed = match held.contains(&Key::Shift) {
            true => FAST,
            false => SPEED,
        };
        // After a pause, it must not jump.
        let passed = passed.as_secs_f32().min(0.1);
        self.eye += way.normalize_or_zero() * speed * passed;
    }

    pub fn forward(&self) -> Vec3 {
        forward(self.yaw, self.pitch)
    }

    /// Moves to where most of the box can be seen, with nothing in between.
    pub fn at(&mut self, map: &Map, (min, max): Bounds) {
        let (middle, size) = ((min + max) / 2.0, max - min);
        let wanted = (size.length() * 1.2).clamp(2.0, 60.0);
        let sides = Vec3::new(size.y * size.z, size.x * size.z, size.x * size.y);
        let mut best = (0.0, middle, self.yaw, self.pitch);
        for pitch in [-0.35, -0.8, 0.0, 0.4] {
            for step in 0..16 {
                let yaw = self.yaw + TAU * step as f32 / 16.0;
                let back = -forward(yaw, pitch);
                let far = way(map, middle, back * wanted) * wanted;
                let seen = sides.dot(back.abs());
                // Of equal places, the first turns the camera least.
                if far * seen > best.0 * 1.01 {
                    best = (far * seen, middle + back * far, yaw, pitch);
                }
            }
        }
        let (_, eye, yaw, pitch) = best;
        (self.eye, self.yaw, self.pitch) = (eye, yaw.rem_euclid(TAU), pitch);
    }
}

/// The share of a way that is free, a little short of the first shape. Shapes
/// around the start don't count.
fn way(map: &Map, start: Vec3, way: Vec3) -> f32 {
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    let models = map.models.iter().flat_map(|model| &model.brushes);
    let hits = map.brushes.iter().chain(moving).chain(models);
    let hits = hits.filter_map(|brush| brush.hit(start, way));
    let first = hits.map(|(share, _)| share).fold(1.0, f32::min);
    (first - 0.2 / way.length()).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_at_a_box_from_a_free_place_in_the_same_room() {
        let map = "isotope-map 1\nspawn at 1 1 0\n\
            box min 0 0 -1 max 6 4 0 texture wall\n\
            box min 0 0 3 max 6 4 4 texture wall\n\
            box min -1 0 0 max 0 4 3 texture wall\n\
            box min 6 0 0 max 7 4 3 texture wall\n\
            box min 0 -1 0 max 6 0 3 texture wall\n\
            box min 0 4 0 max 6 5 3 texture wall\n\
            box min 5 3 0 max 6 4 1 texture crate";
        let map = map_text::parse(map.as_bytes()).unwrap();
        for turn in 0..8 {
            let mut look = Look::from(Vec3::ZERO, turn as f32);
            look.at(&map, (Vec3::new(5.0, 3.0, 0.0), Vec3::new(6.0, 4.0, 1.0)));
            let eye = look.eye;
            let inside = eye.cmpgt(Vec3::ZERO).all() && eye.cmplt(Vec3::new(6.0, 4.0, 3.0)).all();
            assert!(inside, "{eye}");
            let to = (Vec3::new(5.5, 3.5, 0.5) - eye).normalize();
            assert!(forward(look.yaw, look.pitch).dot(to) > 0.999);
            assert!(eye.distance(Vec3::new(5.5, 3.5, 0.5)) > 1.0);
        }
    }

    #[test]
    fn right_is_right() {
        let mut look = Look::default();
        look.fly(
            &HashSet::from([Key::Letter('D')]),
            Duration::from_millis(100),
        );
        assert!(look.eye.distance(Vec3::new(0.0, -0.6, 0.0)) < 1e-5);
    }
}
