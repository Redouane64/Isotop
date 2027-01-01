// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Boxes with round corners. Renderers only know triangles, so a corner is a fan of them
//! whose color fades out within the last pixel.

use crate::glyphs::WHITE;
use crate::{Color, Rect, Source, Ui};
use glam::{Vec2, vec2};
use std::f32::consts::FRAC_PI_2;

impl Ui {
    /// Fills a box whose corners are round. `radius` is in units, and at most half of the
    /// shorter side. Without one, it is the same as [`Ui::fill`].
    pub fn fill_round(&mut self, rect: Rect, radius: f32, color: Color) {
        let pixels = self.to_pixels(rect);
        let r = self.round_pixels(pixels, radius);
        if r <= 0.0 {
            return self.fill(rect, color);
        }
        let Rect { min, max } = pixels;
        // They don't overlap, or a see-through color would show twice.
        for (a, b) in [
            (vec2(min.x + r, min.y), vec2(max.x - r, min.y + r)),
            (vec2(min.x, min.y + r), vec2(max.x, max.y - r)),
            (vec2(min.x + r, max.y - r), vec2(max.x - r, max.y)),
        ] {
            self.push_box(Source::Page(0), Rect { min: a, max: b }, [WHITE; 2], color);
        }
        self.corners(
            pixels,
            r,
            &[(0.0, 1.0), (r - 0.5, 1.0), (r + 0.5, 0.0)],
            color,
        );
    }

    /// Draws the edge of such a box, inside of it. Without a radius, it is the same as
    /// [`Ui::frame`].
    pub fn frame_round(&mut self, rect: Rect, radius: f32, thickness: f32, color: Color) {
        let pixels = self.to_pixels(rect);
        let r = self.round_pixels(pixels, radius);
        if r <= 0.0 {
            return self.frame(rect, thickness, color);
        }
        let Rect { min, max } = pixels;
        let t = (thickness * self.scale).round().clamp(1.0, r);
        for (a, b) in [
            (vec2(min.x + r, min.y), vec2(max.x - r, min.y + t)),
            (vec2(min.x + r, max.y - t), vec2(max.x - r, max.y)),
            (vec2(min.x, min.y + r), vec2(min.x + t, max.y - r)),
            (vec2(max.x - t, min.y + r), vec2(max.x, max.y - r)),
        ] {
            self.push_box(Source::Page(0), Rect { min: a, max: b }, [WHITE; 2], color);
        }
        let inner = r - t;
        let rings = [
            ((inner - 0.5).max(0.0), if inner > 0.0 { 0.0 } else { 1.0 }),
            (inner + 0.5, 1.0),
            (r - 0.5, 1.0),
            (r + 0.5, 0.0),
        ];
        // The line is one pixel wide if the second and the third are the same.
        self.corners(pixels, r, &rings, color);
    }

    /// Whole pixels, so that the corners meet the sides exactly.
    fn round_pixels(&self, pixels: Rect, radius: f32) -> f32 {
        let most = (pixels.size().min_element() / 2.0).floor();
        (radius * self.scale).round().min(most)
    }

    /// Draws all four corners. `rings` have a distance from the middle of a corner, and how
    /// much of the color there is.
    fn corners(&mut self, pixels: Rect, r: f32, rings: &[(f32, f32)], color: Color) {
        let Rect { min, max } = pixels;
        // Off by less than a tenth of a pixel from a circle.
        let steps = (r.sqrt() * 2.0).ceil().clamp(2.0, 64.0) as u32;
        let share = |share: f32| {
            let [red, green, blue, alpha] = color;
            [red, green, blue, (f32::from(alpha) * share).round() as u8]
        };
        for (corner, middle) in [
            vec2(max.x - r, max.y - r),
            vec2(min.x + r, max.y - r),
            vec2(min.x + r, min.y + r),
            vec2(max.x - r, min.y + r),
        ]
        .into_iter()
        .enumerate()
        {
            let seen = Rect {
                min: middle - r,
                max: middle + r,
            };
            if seen.overlap(&self.clip).size().min_element() <= 0.0 {
                continue;
            }
            let along = |step: u32| {
                let angle = (corner as f32 + step as f32 / steps as f32) * FRAC_PI_2;
                Vec2::from_angle(angle)
            };
            for step in 0..steps {
                let (from, to) = (along(step), along(step + 1));
                for pair in rings.windows(2) {
                    let [(near, near_share), (far, far_share)] = [pair[0], pair[1]];
                    if near >= far {
                        continue;
                    }
                    let (near_color, far_color) = (share(near_share), share(far_share));
                    let corners = [
                        (middle + from * near, near_color),
                        (middle + from * far, far_color),
                        (middle + to * far, far_color),
                        (middle + to * near, near_color),
                    ];
                    let corners = corners.map(|(at, color)| (at, WHITE, color));
                    self.push(Source::Page(0), corners);
                }
            }
        }
    }
}
