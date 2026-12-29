// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a camera can show at most, so that the rest need not be drawn.

use glam::Vec3;
use render_api::Camera;

/// Where a camera is, and the four sides of what it shows.
pub struct View {
    pub(crate) eye: Vec3,
    /// What it shows is in front of planes through the eye with these normals.
    sides: [Vec3; 4],
}

impl View {
    /// `aspect` is the width of the picture divided by its height.
    pub fn new(camera: &Camera, aspect: f32) -> Self {
        let axes = camera.view().transpose();
        let [right, up, back] = [axes.x_axis, axes.y_axis, axes.z_axis].map(|a| a.truncate());
        let high = (camera.fov_y / 2.0).tan();
        let (wide, high) = (-back * high * aspect, -back * high);
        let sides = [wide + right, wide - right, high + up, high - up];
        Self {
            eye: camera.position,
            sides: sides.map(Vec3::normalize),
        }
    }

    /// Whether any part of a box may be in the picture.
    pub fn shows(&self, (min, max): (Vec3, Vec3)) -> bool {
        // Drawing something just outside costs little.
        const MARGIN: f32 = 0.01;
        let (middle, half) = ((min + max) / 2.0 - self.eye, (max - min) / 2.0);
        let is_in_front = |side: &Vec3| side.dot(middle) + side.abs().dot(half) > -MARGIN;
        self.sides.iter().all(is_in_front)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::camera;
    use glam::Mat4;

    #[test]
    fn it_shows_what_a_projection_does() {
        let camera = camera(Vec3::new(3.0, -2.0, 1.0), 0.7, -0.4);
        let view = View::new(&camera, 1.6);
        let projection = Mat4::perspective_rh(camera.fov_y, 1.6, 0.05, 2000.0) * camera.view();
        let mut shown = 0;
        for i in 0..8000 {
            let at = Vec3::new((i % 20) as f32, (i / 20 % 20) as f32, (i / 400) as f32);
            let point = camera.position + (at - 9.7) * 1.3;
            let p = projection * point.extend(1.0);
            let expected = p.w > 0.0 && p.x.abs() < p.w && p.y.abs() < p.w;
            let close = 0.02 + 0.01 * p.w.abs();
            let on_edge = (p.x.abs() - p.w).abs() < close || (p.y.abs() - p.w).abs() < close;
            assert!(on_edge || view.shows((point, point)) == expected, "{point}");
            shown += usize::from(expected);
        }
        assert!((200..4000).contains(&shown), "{shown}");
        // A box around the eye reaches into the picture, although no corner does.
        let eye = camera.position;
        assert!(view.shows((eye - 1.0, eye + 1.0)));
    }
}
