// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Raster, Texture, pixel};
use glam::{I64Vec2, Vec2, Vec3, Vec4};
use render_api::{Overlay, OverlayPart, OverlayVertex, RenderError, TextureId};
use std::collections::HashMap;

/// Corners are rounded to this part of a pixel, as graphics cards do. Whole
/// numbers then decide exactly which triangle has a pixel on a shared edge.
const STEPS: i64 = 256;

impl Raster<'_> {
    /// `overlay` must be valid.
    pub fn overlay(
        &mut self,
        overlay: &Overlay,
        textures: &HashMap<TextureId, Texture>,
    ) -> Result<(), RenderError> {
        for part in &overlay.parts {
            let texture = textures.get(&part.texture);
            let texture = texture.ok_or(RenderError::UnknownTexture(part.texture))?;
            let indices = part.indices.start as usize..part.indices.end as usize;
            for triangle in overlay.indices[indices].as_chunks::<3>().0 {
                let corners = triangle.map(|i| overlay.vertices[i as usize]);
                self.flat_triangle(corners, part, texture);
            }
        }
        Ok(())
    }

    fn flat_triangle(
        &mut self,
        mut corners: [OverlayVertex; 3],
        part: &OverlayPart,
        texture: &Texture,
    ) {
        let place = |v: &OverlayVertex| {
            let steps = (Vec2::from(v.position) * STEPS as f32).round();
            I64Vec2::new(steps.x as i64, steps.y as i64)
        };
        // Positive if `c` is on the right of the way from `a` to `b`.
        let side = |a: I64Vec2, b: I64Vec2, c: I64Vec2| (b - a).perp_dot(c - a);
        let area = side(place(&corners[0]), place(&corners[1]), place(&corners[2]));
        if area == 0 {
            return;
        }
        if area < 0 {
            corners.swap(1, 2);
        }
        let p = corners.each_ref().map(place);
        let edges = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
        // A middle on a top or left edge is inside, on any other it is not.
        let least = edges.map(|(a, b)| {
            let along = b - a;
            let is_top_or_left = along.y < 0 || (along.y == 0 && along.x > 0);
            i64::from(!is_top_or_left)
        });

        let [first, second, third] = corners.map(|c| {
            let color = c.color.map(f32::from);
            (Vec2::from(c.uv), Vec4::from(color) / 255.0)
        });
        let area = area.abs() as f32;
        let shares = |at: I64Vec2| edges.map(|(a, b)| side(a, b, at));
        let uv = |shares: [i64; 3]| {
            let [a, b, c] = shares.map(|s| s as f32 / area);
            first.0 * a + second.0 * b + third.0 * c
        };
        let start = shares(p[0]);
        let next = |along| uv(shares(p[0] + along)) - uv(start);
        let (right, down) = (next(I64Vec2::X * STEPS), next(I64Vec2::Y * STEPS));

        // Places on the texture are rounded as well. A letter must look the same wherever
        // it is among the others, whose order depends on which was needed first.
        let finest = texture.size() * STEPS as f32;

        let [min, max] = [p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2])];
        let [left, top, clip_right, bottom] = part.clip;
        let bound = |steps: i64, low: u32, high: u32| {
            (steps.div_euclid(STEPS)).clamp(i64::from(low.min(high)), i64::from(high)) as u32
        };
        let (width, height) = (self.width.min(clip_right), self.height.min(bottom));
        for y in bound(min.y, top, height)..bound(max.y + STEPS, top, height) {
            for x in bound(min.x, left, width)..bound(max.x + STEPS, left, width) {
                let middle = I64Vec2::new(x.into(), y.into()) * STEPS + STEPS / 2;
                let shares = shares(middle);
                if shares
                    .iter()
                    .zip(least)
                    .any(|(share, least)| *share < least)
                {
                    continue;
                }
                let [a, b, c] = shares.map(|s| s as f32 / area);
                let tint = first.1 * a + second.1 * b + third.1 * c;
                let texel = (uv(shares) * finest).round() / finest;
                let color = texture.sample(texel, right, down) * tint;
                let i = (y * self.width + x) as usize * 4;
                let place = &mut self.color[i..i + 4];
                let behind = Vec3::new(place[0].into(), place[1].into(), place[2].into());
                let mixed = (behind / 255.0).lerp(color.truncate(), color.w);
                place.copy_from_slice(&pixel(mixed));
            }
        }
    }
}
