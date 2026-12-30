// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Water as the player sees it: its surface from both sides, and the fog in it.

use crate::scene::lightmap_at;
use assets::{Material, Texture};
use glam::{Vec2, Vec3};
use map_api::{Volume, VolumeKind, under_water};
use map_build::Level;
use render_api::{Fog, Vertex};
use std::time::Duration;

/// How long a wave takes until the next one is in its place.
const WAVE_SECONDS: f64 = 6.0;
/// Of the fog under water.
const NEAR: f32 = 0.25;
const END: f32 = 16.0;

/// All water of a map.
pub(crate) struct Waters {
    volumes: Vec<Volume>,
    /// For each volume, the average light on its surface.
    lights: Vec<Vec3>,
    /// The heights of the surfaces, each once.
    levels: Vec<f32>,
}

impl Waters {
    pub fn new(volumes: Vec<Volume>, level: &Level) -> Self {
        let mut sums = vec![(Vec3::ZERO, 0.0); volumes.len()];
        for part in &level.parts {
            let Some(water) = part.water else { continue };
            let page = &level.pages[part.page];
            for triangle in part.indices.as_chunks::<3>().0 {
                let corners = triangle.map(|i| &part.vertices[i as usize]);
                let [a, b, c] = corners.map(|v| Vec3::from(v.position));
                let area = (b - a).cross(c - a).length();
                let middle = corners.map(|v| Vec2::from(v.light_uv)).iter().sum::<Vec2>() / 3.0;
                // Between its middle and each corner.
                for corner in corners {
                    let place = middle.lerp(corner.light_uv.into(), 0.5);
                    sums[water].0 += lightmap_at(page, place) * area;
                    sums[water].1 += area;
                }
            }
        }
        let is_water = |v: &&Volume| matches!(v.kind, VolumeKind::Water { .. });
        let levels = volumes.iter().filter(is_water).map(|v| v.max.z);
        let mut levels: Vec<f32> = levels.collect();
        levels.sort_by(f32::total_cmp);
        levels.dedup();
        let light = |(sum, area): (Vec3, f32)| sum / area.max(f32::MIN_POSITIVE);
        Self {
            lights: sums.into_iter().map(light).collect(),
            volumes,
            levels,
        }
    }

    /// `look` returns the material and the picture of a texture of the map.
    pub fn fog<'a>(
        &self,
        eye: Vec3,
        look: impl Fn(usize) -> (&'a Material, &'a Texture),
    ) -> Option<Fog> {
        let volume = under_water(&self.volumes, eye)?.volume;
        let VolumeKind::Water { paint } = self.volumes[volume].kind else {
            return None;
        };
        let (material, texture) = look(paint.texture);
        // The smallest version of a picture is its average.
        let [r, g, b, _] = texture.rgba.last_chunk().copied().unwrap_or([128; 4]);
        let average = Vec3::new(r.into(), g.into(), b.into()) / 255.0;
        let light = self.lights[volume] + material.glow;
        Some(Fog {
            color: (average * light).min(Vec3::ONE).into(),
            near: NEAR,
            end: END,
        })
    }

    /// Cuts triangles where they go through a surface, three corners for each.
    pub fn cut(&self, triangles: Vec<Vertex>) -> Vec<Vec<Vertex>> {
        let mut pieces = vec![triangles];
        for &level in &self.levels {
            let halves = |piece: Vec<Vertex>| {
                let heights = piece.iter().map(|v| v.position[2] - level);
                let (low, high) = heights.fold((0.0f32, 0.0f32), |(low, high), height| {
                    (low.min(height), high.max(height))
                });
                if low == 0.0 || high == 0.0 {
                    return vec![piece];
                }
                vec![half(&piece, level, 1.0), half(&piece, level, -1.0)]
            };
            pieces = pieces.into_iter().flat_map(halves).collect();
        }
        pieces
    }
}

/// The part of triangles above a level, or below it if `side` is -1.
fn half(triangles: &[Vertex], level: f32, side: f32) -> Vec<Vertex> {
    let height = |v: &Vertex| (v.position[2] - level) * side;
    let mut left = Vec::new();
    for triangle in triangles.as_chunks::<3>().0 {
        let mut corners = Vec::new();
        for (i, a) in triangle.iter().enumerate() {
            let b = &triangle[(i + 1) % 3];
            if height(a) >= 0.0 {
                corners.push(*a);
            }
            if height(a) * height(b) < 0.0 {
                // The same for both halves, so that there is no gap between them.
                let (a, b) = match a.position[2] < b.position[2] {
                    true => (a, b),
                    false => (b, a),
                };
                corners.push(between(a, b, level));
            }
        }
        for i in 2..corners.len() {
            left.extend([corners[0], corners[i - 1], corners[i]]);
        }
    }
    left
}

/// Where the edge from `a` to `b` goes through a level.
fn between(a: &Vertex, b: &Vertex, level: f32) -> Vertex {
    let share = (level - a.position[2]) / (b.position[2] - a.position[2]);
    let mix = |a: f32, b: f32| a + (b - a) * share;
    let pair = |a: [f32; 2], b: [f32; 2]| [mix(a[0], b[0]), mix(a[1], b[1])];
    let ([ax, ay, _], [bx, by, _]) = (a.position, b.position);
    Vertex {
        position: [mix(ax, bx), mix(ay, by), level],
        uv: pair(a.uv, b.uv),
        light_uv: pair(a.light_uv, b.light_uv),
    }
}

/// Adds the same triangles facing the other way.
pub(crate) fn both_sides(indices: &[u32]) -> Vec<u32> {
    let below = indices.as_chunks::<3>().0.iter();
    let below = below.flat_map(|&[a, b, c]| [a, c, b]);
    indices.iter().copied().chain(below).collect()
}

/// For `Material::Water`, from how long textures have been scrolling.
pub(crate) fn wave(time: Duration) -> f32 {
    (time.as_secs_f64() / WAVE_SECONDS).fract() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_leaves_nothing_out() {
        let corner = |x: f32, z: f32| Vertex {
            position: [x, 0.0, z],
            uv: [x, -z],
            light_uv: [x / 8.0, z / 8.0],
        };
        let [a, b, c, d] =
            [(0.0, 0.0), (4.0, 1.0), (4.0, 6.0), (0.0, 5.0)].map(|(x, z)| corner(x, z));
        let waters = Waters {
            volumes: Vec::new(),
            lights: Vec::new(),
            levels: vec![-1.0, 0.0, 2.0, 5.5, 6.0],
        };
        let pieces = waters.cut(vec![a, b, c, a, c, d]);
        assert_eq!(pieces.len(), 3);
        let mut area = 0.0;
        for piece in &pieces {
            for triangle in piece.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|v| Vec3::from(v.position));
                let across = (b - a).cross(c - a);
                assert!(across.y <= 0.0, "it still faces the same way");
                area -= across.y / 2.0;
            }
            let heights = piece.iter().map(|v| v.position[2]);
            let (low, high) = heights.fold((9.0f32, -9.0f32), |(low, high), z| {
                (low.min(z), high.max(z))
            });
            assert!(!waters.levels.iter().any(|&z| low < z && z < high));
            for v in piece {
                let [x, _, z] = v.position;
                assert!((v.uv[0] - x).abs() < 1e-5 && (v.uv[1] + z).abs() < 1e-5);
            }
        }
        assert!((area - 20.0).abs() < 1e-4, "{area}");
    }
}
