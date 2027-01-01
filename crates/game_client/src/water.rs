// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Water as the player sees it: its surface from both sides, and the fog in it.

use crate::scene::lightmap_at;
use assets::{Material, Texture};
use glam::{Vec2, Vec3};
use map_api::{Volume, VolumeKind, under_water};
use map_build::Part;
use render_api::{Fog, Vertex};
use std::time::Duration;

/// How long a wave takes until the next one is in its place.
const WAVE_SECONDS: f64 = 6.0;
/// Of the fog under water.
const NEAR: f32 = 0.25;
const END: f32 = 16.0;
/// Of a whole map. Each makes another mesh.
pub(crate) const MAX_CUTS: usize = 20_000;

/// A place of a lightmap, and how much it counts.
#[derive(Clone, Copy)]
struct Sample {
    page: usize,
    uv: Vec2,
    area: f32,
}

/// All water of a map.
pub(crate) struct Waters {
    volumes: Vec<Volume>,
    /// For each volume, the average light on its surface, or in it if it has none.
    lights: Vec<Vec3>,
    /// For each volume, the places where its light is looked up. Most maps have many more
    /// triangles elsewhere, so they are found only once.
    samples: Vec<Vec<Sample>>,
    /// The heights of the surfaces, each once.
    levels: Vec<f32>,
}

impl Waters {
    pub fn new(volumes: Vec<Volume>, parts: &[&Part], pages: &[Vec<u8>]) -> Self {
        let is_water = |v: &&Volume| matches!(v.kind, VolumeKind::Water { .. });
        let levels = volumes.iter().filter(is_water).map(|v| v.max.z);
        let mut levels: Vec<f32> = levels.collect();
        levels.sort_by(f32::total_cmp);
        levels.dedup();
        let mut waters = Self {
            lights: Vec::new(),
            samples: samples(&volumes, parts),
            volumes,
            levels,
        };
        waters.relight(pages);
        waters
    }

    /// Finds the light again, after the lightmaps changed.
    pub fn relight(&mut self, pages: &[Vec<u8>]) {
        let light = |places: &Vec<Sample>| {
            let of = |sample: &Sample| lightmap_at(&pages[sample.page], sample.uv) * sample.area;
            let area: f32 = places.iter().map(|sample| sample.area).sum();
            places.iter().map(of).sum::<Vec3>() / area.max(f32::MIN_POSITIVE)
        };
        self.lights = self.samples.iter().map(light).collect();
    }

    /// `look` returns the material and the picture of a texture of the map.
    pub fn fog<'a>(
        &self,
        eye: Vec3,
        look: impl Fn(usize) -> (&'a Material, &'a Texture),
    ) -> Option<Fog> {
        let volume = under_water(&self.volumes, eye)?.volume;
        let VolumeKind::Water { paint, .. } = self.volumes[volume].kind else {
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
    /// `cuts` is how many there may still be. Without enough, they stay whole.
    pub fn cut(&self, triangles: Vec<Vertex>, cuts: &mut usize) -> Vec<Vec<Vertex>> {
        let heights = || triangles.iter().map(|v| v.position[2]);
        let (low, high) = (
            heights().fold(f32::MAX, f32::min),
            heights().fold(f32::MIN, f32::max),
        );
        let levels = self.levels.iter().filter(|&&z| low < z && z < high);
        let levels: Vec<f32> = levels.copied().collect();
        let Some(left) = cuts.checked_sub(levels.len()) else {
            return vec![triangles];
        };
        *cuts = left;
        let half = |shapes: &[Vec<Vertex>], level, side| -> Vec<_> {
            shapes.iter().map(|s| half(s, level, side)).collect()
        };
        let mut above: Vec<_> = triangles.chunks(3).map(<[_]>::to_vec).collect();
        let mut pieces = Vec::new();
        for level in levels {
            pieces.push(half(&above, level, -1.0));
            above = half(&above, level, 1.0);
        }
        pieces.push(above);
        let flat = |shapes: Vec<Vec<Vertex>>| {
            let shapes = shapes.iter();
            let triangles = shapes.flat_map(|s| (2..s.len()).flat_map(|i| [s[0], s[i - 1], s[i]]));
            triangles.collect()
        };
        pieces.into_iter().map(flat).collect()
    }
}

/// For each volume, places on its surface. Water up to the ceiling shows none, so what is in
/// it counts.
fn samples(volumes: &[Volume], parts: &[&Part]) -> Vec<Vec<Sample>> {
    let mut samples: Vec<Vec<Sample>> = volumes.iter().map(|_| Vec::new()).collect();
    for part in parts {
        if let Some(water) = part.water {
            samples[water].extend(places(part).map(|(_, sample)| sample));
        }
    }
    let has_none = |i: &usize| samples[*i].iter().all(|sample| sample.area == 0.0);
    let full = |i: &usize| has_none(i) && volumes[*i].water().is_some();
    let full: Vec<usize> = (0..volumes.len()).filter(full).collect();
    if full.is_empty() {
        return samples;
    }
    let still = |part: &&&Part| part.water.is_none() && part.mover.is_none();
    for (place, sample) in parts.iter().filter(still).flat_map(|part| places(part)) {
        for &i in &full {
            let Volume { min, max, .. } = volumes[i];
            if place.cmpge(min).all() && place.cmple(max).all() {
                samples[i].push(sample);
            }
        }
    }
    samples
}

/// Three places on each triangle.
fn places(part: &Part) -> impl Iterator<Item = (Vec3, Sample)> {
    part.indices.as_chunks::<3>().0.iter().flat_map(|triangle| {
        let corners = triangle.map(|i| {
            let vertex = &part.vertices[i as usize];
            (Vec3::from(vertex.position), Vec2::from(vertex.light_uv))
        });
        let [a, b, c] = corners.map(|(place, _)| place);
        let area = (b - a).cross(c - a).length();
        let middle = (a + b + c) / 3.0;
        let middle_uv = corners.iter().map(|(_, uv)| uv).sum::<Vec2>() / 3.0;
        // Between its middle and each corner.
        corners.map(|(corner, uv)| {
            let sample = Sample {
                page: part.page,
                uv: middle_uv.lerp(uv, 0.5),
                area,
            };
            (middle.lerp(corner, 0.5), sample)
        })
    })
}

/// The part of a convex shape above a level, or below it if `side` is -1.
fn half(shape: &[Vertex], level: f32, side: f32) -> Vec<Vertex> {
    let height = |v: &Vertex| (v.position[2] - level) * side;
    let mut left = Vec::new();
    for (i, a) in shape.iter().enumerate() {
        let b = &shape[(i + 1) % shape.len()];
        if height(a) >= 0.0 {
            left.push(*a);
        }
        if height(a) * height(b) < 0.0 {
            // The same for both halves, so that there is no gap between them.
            let (a, b) = match a.position[2] < b.position[2] {
                true => (a, b),
                false => (b, a),
            };
            left.push(between(a, b, level));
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
        // Close enough between two corners of one face.
        normal: Vec3::from(a.normal)
            .lerp(b.normal.into(), share)
            .normalize_or_zero()
            .into(),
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
    use map_build::{Quality, Settings};

    #[test]
    fn fog_is_as_bright_as_the_light_on_the_surface_or_in_full_water() {
        let map = |water: &str| {
            let text = format!(
                "isotope-map 1\nspawn at 0 0 0\nambient 40 40 40\nlight at 0 0 2 radius 9
                 box min -4 -4 -1 max 4 4 0 texture wall
                 box min -4 -4 3 max 4 4 4 texture wall
                 water min -3 -3 0 max 3 3 {water} texture wall"
            );
            map_text::parse(text.as_bytes()).unwrap()
        };
        let texture = Texture::new(1, 1, vec![255; 4]).unwrap();
        for (height, eye, is_wet) in [("1", 0.5, true), ("3", 0.5, true), ("1", 1.0, false)] {
            let map = map(height);
            let settings = Settings {
                quality: Quality::Preview,
                threads: 1,
            };
            let level = map_build::build(&map, &[], settings).unwrap();
            let parts: Vec<&Part> = level.parts.iter().collect();
            let waters = Waters::new(map.volumes, &parts, &level.pages);
            let material = Material::plain("wall");
            let fog = waters.fog(Vec3::Z * eye, |_| (&material, &texture));
            assert_eq!(fog.is_some(), is_wet, "{height} {eye}");
            assert!(fog.is_none_or(|fog| fog.color[0] > 0.2), "{fog:?}");
        }
    }

    #[test]
    fn a_cut_leaves_nothing_out() {
        let corner = |x: f32, z: f32| Vertex {
            position: [x, 0.0, z],
            normal: [0.0, -1.0, 0.0],
            uv: [x, -z],
            light_uv: [x / 8.0, z / 8.0],
        };
        let [a, b, c, d] =
            [(0.0, 0.0), (4.0, 1.0), (4.0, 6.0), (0.0, 5.0)].map(|(x, z)| corner(x, z));
        let waters = Waters {
            volumes: Vec::new(),
            lights: Vec::new(),
            samples: Vec::new(),
            levels: vec![-1.0, 0.0, 2.0, 5.5, 6.0],
        };
        let whole = waters.cut(vec![a, b, c, a, c, d], &mut 1);
        assert_eq!(whole.len(), 1, "that would be 2 cuts");
        let mut cuts = 5;
        let pieces = waters.cut(vec![a, b, c, a, c, d], &mut cuts);
        assert_eq!(cuts, 3);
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
