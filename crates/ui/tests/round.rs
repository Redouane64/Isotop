// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How much each pixel of a box with round corners is covered.

use glam::vec2;
use ui::{Rect, Ui};

const WHITE: [u8; 4] = [255; 4];

/// How much color lies on the middle of each pixel, added up over all triangles.
fn covered(draw: impl FnOnce(&mut Ui)) -> Vec<Vec<f32>> {
    let mut renderer = (render_soft::BACKEND.create)(render_api::Target::Offscreen {
        width: 480,
        height: 270,
    })
    .unwrap();
    let mut ui = Ui::new();
    ui.begin([480, 270], 1.0);
    draw(&mut ui);
    let overlay = ui.finish(renderer.as_mut()).unwrap();
    let mut pixels = vec![vec![0.0; 40]; 40];
    for triangle in overlay.indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|i| &overlay.vertices[i as usize]);
        let [pa, pb, pc] = [a, b, c].map(|v| glam::Vec2::from(v.position));
        let area = (pb - pa).perp_dot(pc - pa);
        if area.abs() < 1e-6 {
            continue;
        }
        for (y, row) in pixels.iter_mut().enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                // A bit beside the middle, where no edges meet.
                let at = vec2(x as f32 + 0.5003, y as f32 + 0.5001);
                let u = (pb - at).perp_dot(pc - at) / area;
                let v = (pc - at).perp_dot(pa - at) / area;
                let w = 1.0 - u - v;
                if u >= 0.0 && v >= 0.0 && w >= 0.0 {
                    let alpha = [(u, a), (v, b), (w, c)].map(|(n, v)| n * f32::from(v.color[3]));
                    *pixel += alpha.iter().sum::<f32>() / 255.0;
                }
            }
        }
    }
    pixels
}

#[test]
fn round_boxes_have_no_gaps_and_cover_nothing_twice() {
    let rect = Rect::new(vec2(3.0, 4.0), vec2(30.0, 22.0));
    for radius in [0.0, 1.0, 4.0, 8.0, 11.0, 500.0] {
        let r = f32::min(radius, 11.0);
        let inner = Rect::new(rect.min + r, rect.size() - 2.0 * r);
        for is_filled in [true, false] {
            let pixels = covered(|ui| match is_filled {
                true => ui.fill_round(rect, radius, WHITE),
                false => ui.frame_round(rect, radius, 1.0, WHITE),
            });
            for (y, row) in pixels.iter().enumerate() {
                for (x, covered) in row.iter().enumerate() {
                    let at = vec2(x as f32 + 0.5, y as f32 + 0.5);
                    // Below zero inside of the round box.
                    let nearest = at.clamp(inner.min, inner.max);
                    let side = (at - rect.min).min(rect.max - at).min_element();
                    let distance = match nearest == at {
                        true => -side,
                        false => at.distance(nearest) - r,
                    };
                    let expected = match is_filled {
                        true => (0.5 - distance).clamp(0.0, 1.0),
                        false => 1.0 - (distance + 0.5).abs().min(1.0),
                    };
                    let error = (covered - expected).abs();
                    assert!(
                        error < 0.15,
                        "{radius} {is_filled} {at}: {covered} {expected}"
                    );
                }
            }
        }
    }
}
