// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Projected flat marks clipped onto map and mover surfaces, with a global cap
//! and smooth fade-out for the oldest dynamic marks.

use crate::air::Lit;
use glam::{Vec2, Vec3};
use map_build::Part;
use physics_api::Pose;
use render_api::{Draw, Material, MeshData, MeshId, RenderError, Renderer, TextureId, Vertex};
use std::collections::{HashSet, VecDeque};
use std::time::Duration;

/// Default maximum number of dynamic marks kept at once.
pub const DEFAULT_MAX_MARKS: usize = 128;
/// Small push along the surface normal so marks sit cleanly in front of the wall.
const SURFACE_OFFSET: f32 = 0.002;
/// Minimum cosine between a triangle normal and the mark's facing normal.
const NORMAL_DOT_MIN: f32 = 0.25;
/// Seconds over which the oldest marks near the cap fade to transparent.
const FADE_SECONDS: f32 = 2.0;
/// Cap on triangles produced by a single mark to bound geometry on dense meshes.
const MAX_MARK_TRIANGLES: usize = 256;
/// Number of recent `(tick, number)` keys remembered for packet deduplication.
const MAX_SEEN_KEYS: usize = 512;

/// Clipped geometry belonging to a single map `Part`.
pub(crate) struct ClippedPiece {
    pub part_index: usize,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub bounds: (Vec3, Vec3),
}

/// Output of projecting and clipping a mark box against scene parts.
#[derive(Default)]
pub(crate) struct ClipResult {
    pub pieces: Vec<ClippedPiece>,
    /// `Part::texture` of the triangle closest to the mark center, for surface lookup.
    pub primary_texture: Option<usize>,
}

/// One uploaded mesh piece of a placed mark.
pub(crate) struct MarkPiece {
    pub part_index: usize,
    pub mesh: MeshId,
    pub bounds: (Vec3, Vec3),
}

/// A clipped mark ready to draw.
pub(crate) struct PlacedMark {
    pub pieces: Vec<MarkPiece>,
    pub texture: TextureId,
    pub glow: f32,
    pub mover: Option<usize>,
}

impl PlacedMark {
    pub fn destroy(self, renderer: &mut dyn Renderer) {
        for piece in self.pieces {
            renderer.destroy_mesh(piece.mesh);
        }
    }
}

struct DynamicMark {
    placed: PlacedMark,
    fading_since: Option<Duration>,
    alpha: f32,
}

/// Holds fixed map marks and capped, fading dynamic marks.
pub(crate) struct Marks {
    fixed: Vec<PlacedMark>,
    dynamic: VecDeque<DynamicMark>,
    /// Deduplicates repeated network packets.
    seen_set: HashSet<(u32, u8)>,
    seen_order: VecDeque<(u32, u8)>,
    limit: usize,
}

impl Default for Marks {
    fn default() -> Self {
        Self {
            fixed: Vec::new(),
            dynamic: VecDeque::new(),
            seen_set: HashSet::new(),
            seen_order: VecDeque::new(),
            limit: DEFAULT_MAX_MARKS,
        }
    }
}

impl Marks {
    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn set_limit(&mut self, renderer: &mut dyn Renderer, limit: usize) {
        self.limit = limit;
        while self.dynamic.len() > self.limit {
            if let Some(old) = self.dynamic.pop_front() {
                old.placed.destroy(renderer);
            }
        }
    }

    pub fn fixed_count(&self) -> usize {
        self.fixed.len()
    }

    pub fn dynamic_count(&self) -> usize {
        self.dynamic.len()
    }

    pub fn oldest_dynamic_alpha(&self) -> Option<f32> {
        self.dynamic.front().map(|mark| mark.alpha)
    }

    /// Returns `true` if this `(tick, number)` has not been seen before, recording it.
    pub fn record_key(&mut self, key: (u32, u8)) -> bool {
        if !self.seen_set.insert(key) {
            return false;
        }
        self.seen_order.push_back(key);
        if self.seen_order.len() > MAX_SEEN_KEYS
            && let Some(old) = self.seen_order.pop_front()
        {
            self.seen_set.remove(&old);
        }
        true
    }

    pub fn add_fixed(&mut self, placed: PlacedMark) {
        self.fixed.push(placed);
    }

    pub fn add_dynamic(&mut self, renderer: &mut dyn Renderer, placed: PlacedMark, now: Duration) {
        if self.limit == 0 {
            placed.destroy(renderer);
            return;
        }
        while self.dynamic.len() >= self.limit {
            if let Some(old) = self.dynamic.pop_front() {
                old.placed.destroy(renderer);
            }
        }
        self.dynamic.push_back(DynamicMark {
            placed,
            fading_since: None,
            alpha: 1.0,
        });
        self.mark_oldest_for_fade(now);
    }

    /// Advances fading on the oldest dynamic marks and frees any that have vanished.
    pub fn step(&mut self, renderer: &mut dyn Renderer, now: Duration) {
        self.mark_oldest_for_fade(now);
        for mark in &mut self.dynamic {
            if let Some(start) = mark.fading_since {
                let elapsed = now.saturating_sub(start).as_secs_f32();
                mark.alpha = (1.0 - elapsed / FADE_SECONDS).clamp(0.0, 1.0);
            }
        }
        while let Some(front) = self.dynamic.front() {
            if front.alpha > 0.0 {
                break;
            }
            if let Some(old) = self.dynamic.pop_front() {
                old.placed.destroy(renderer);
            }
        }
    }

    fn mark_oldest_for_fade(&mut self, now: Duration) {
        if self.limit <= 1 {
            return;
        }
        let fade_window = (self.limit / 8).clamp(1, 16);
        let keep_full = self.limit.saturating_sub(fade_window);
        let fading = self.dynamic.len().saturating_sub(keep_full);
        for mark in self.dynamic.iter_mut().take(fading) {
            mark.fading_since.get_or_insert(now);
        }
    }

    /// Emits `Material::Mark` draws for all visible fixed and dynamic marks in listing order.
    #[allow(clippy::too_many_arguments)]
    pub fn draws<'a>(
        &self,
        movers: &[Pose],
        part_info: impl Fn(usize, Pose) -> (TextureId, Vec3, Vec3, u8),
        may_show: impl Fn((Vec3, Vec3)) -> bool,
        out: &mut Vec<Draw<'a>>,
    ) {
        let fixed = self.fixed.iter().map(|placed| (placed, 1.0f32));
        let dynamic = self
            .dynamic
            .iter()
            .filter(|mark| mark.alpha > 0.0)
            .map(|mark| (&mark.placed, mark.alpha));
        for (placed, alpha) in fixed.chain(dynamic) {
            let pose = match placed.mover {
                Some(mover) => movers.get(mover).copied().unwrap_or_default(),
                None => Pose::HOME,
            };
            if pose.is_gone() {
                continue;
            }
            let transform = pose.matrix();
            for piece in &placed.pieces {
                let bounds = moved_bounds(pose, piece.bounds);
                if !may_show(bounds) {
                    continue;
                }
                let (lightmap, tint, added_glow, lights) = part_info(piece.part_index, pose);
                out.push(Draw {
                    mesh: piece.mesh,
                    material: Material::Mark {
                        albedo: placed.texture,
                        lightmap,
                        tint,
                        glow: added_glow + Vec3::splat(placed.glow),
                        alpha,
                    },
                    transform,
                    bones: &[],
                    vertices: &[],
                    lights,
                });
            }
        }
    }

    pub fn destroy(self, renderer: &mut dyn Renderer) {
        for mark in self.fixed {
            mark.destroy(renderer);
        }
        for mark in self.dynamic {
            mark.placed.destroy(renderer);
        }
    }
}

/// Uploads all clipped pieces of a mark to the renderer.
pub(crate) fn upload_clipped(
    renderer: &mut dyn Renderer,
    pieces: Vec<ClippedPiece>,
    texture: TextureId,
    glow: f32,
    mover: Option<usize>,
) -> Result<Option<PlacedMark>, RenderError> {
    if pieces.is_empty() {
        return Ok(None);
    }
    let mut uploaded = Vec::with_capacity(pieces.len());
    for piece in pieces {
        match renderer.create_mesh(&MeshData {
            vertices: &piece.vertices,
            indices: &piece.indices,
            pieces: &[],
        }) {
            Ok(mesh) => uploaded.push(MarkPiece {
                part_index: piece.part_index,
                mesh,
                bounds: piece.bounds,
            }),
            Err(error) => {
                for done in uploaded {
                    renderer.destroy_mesh(done.mesh);
                }
                return Err(error);
            }
        }
    }
    Ok(Some(PlacedMark {
        pieces: uploaded,
        texture,
        glow,
        mover,
    }))
}

/// Projects a square mark of side `size` centered at `place` facing `normal` (rotated by
/// `turn` radians around `normal`) onto all matching non-water map `Part`s, clipping
/// triangles cleanly at surface and box edges.
pub(crate) fn clip_mark<'a>(
    place: Vec3,
    normal: Vec3,
    size: f32,
    turn: f32,
    mover: Option<usize>,
    parts: impl IntoIterator<Item = (usize, &'a Part, (Vec3, Vec3))>,
) -> ClipResult {
    let Some(n) = normal.try_normalize() else {
        return ClipResult::default();
    };
    if !(size.is_finite() && size > 0.0 && place.is_finite() && turn.is_finite()) {
        return ClipResult::default();
    }
    let (right, up) = map_api::Mark::axes(n.as_dvec3(), f64::from(turn).to_degrees());
    let (right, up) = (right.as_vec3(), up.as_vec3());

    let half = size * 0.5;
    let depth = (size * 0.35).clamp(0.08, 0.5);
    let extent = right.abs() * half + up.abs() * half + n.abs() * depth;
    let box_min = place - extent;
    let box_max = place + extent;

    let planes = [
        (right, half),
        (-right, half),
        (up, half),
        (-up, half),
        (n, depth),
        (-n, depth),
    ];

    let mut result = ClipResult::default();
    let mut best_distance = f32::INFINITY;
    let mut total_triangles = 0usize;

    let mut poly_a: Vec<ClipVertex> = Vec::with_capacity(12);
    let mut poly_b: Vec<ClipVertex> = Vec::with_capacity(12);

    for (part_index, part, (pmin, pmax)) in parts {
        if part.mover != mover || part.water.is_some() {
            continue;
        }
        if !overlaps((box_min, box_max), (pmin, pmax)) {
            continue;
        }
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);

        for &[i0, i1, i2] in part.indices.as_chunks::<3>().0 {
            if total_triangles >= MAX_MARK_TRIANGLES {
                break;
            }
            let v0 = part.vertices[i0 as usize];
            let v1 = part.vertices[i1 as usize];
            let v2 = part.vertices[i2 as usize];
            let p0 = Vec3::from(v0.position);
            let p1 = Vec3::from(v1.position);
            let p2 = Vec3::from(v2.position);
            let tri_normal = (p1 - p0).cross(p2 - p0).normalize_or_zero();
            if tri_normal.dot(n) < NORMAL_DOT_MIN {
                continue;
            }

            poly_a.clear();
            poly_a.push(ClipVertex::from_vertex(v0));
            poly_a.push(ClipVertex::from_vertex(v1));
            poly_a.push(ClipVertex::from_vertex(v2));

            for &(plane_normal, limit) in &planes {
                clip_against_plane(&poly_a, &mut poly_b, place, plane_normal, limit);
                std::mem::swap(&mut poly_a, &mut poly_b);
                if poly_a.len() < 3 {
                    break;
                }
            }
            if poly_a.len() < 3 {
                continue;
            }

            // Of what is left of it, because the middle of a large one can be far away.
            let sum: Vec3 = poly_a.iter().map(|corner| corner.position).sum();
            let dist = (sum / poly_a.len() as f32).distance_squared(place);
            if dist < best_distance {
                best_distance = dist;
                result.primary_texture = Some(part.texture);
            }

            let base = vertices.len() as u32;
            for cv in &poly_a {
                let vn = cv.normal.try_normalize().unwrap_or(n);
                let offset_pos = cv.position + vn * SURFACE_OFFSET;
                let rel = cv.position - place;
                let uv = [
                    (rel.dot(right) / size + 0.5).clamp(0.0, 1.0),
                    (0.5 - rel.dot(up) / size).clamp(0.0, 1.0),
                ];
                min = min.min(offset_pos);
                max = max.max(offset_pos);
                vertices.push(Vertex {
                    position: offset_pos.to_array(),
                    normal: vn.to_array(),
                    uv,
                    light_uv: cv.light_uv.to_array(),
                });
            }
            for i in 1..(poly_a.len() as u32 - 1) {
                if total_triangles >= MAX_MARK_TRIANGLES {
                    break;
                }
                indices.extend_from_slice(&[base, base + i, base + i + 1]);
                total_triangles += 1;
            }
        }

        if !indices.is_empty() {
            result.pieces.push(ClippedPiece {
                part_index,
                vertices,
                indices,
                bounds: (min, max),
            });
        }
        if total_triangles >= MAX_MARK_TRIANGLES {
            break;
        }
    }

    result
}

#[derive(Clone, Copy)]
struct ClipVertex {
    position: Vec3,
    normal: Vec3,
    light_uv: Vec2,
}

impl ClipVertex {
    fn from_vertex(v: Vertex) -> Self {
        Self {
            position: v.position.into(),
            normal: v.normal.into(),
            light_uv: v.light_uv.into(),
        }
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            position: self.position.lerp(other.position, t),
            normal: self.normal.lerp(other.normal, t),
            light_uv: self.light_uv.lerp(other.light_uv, t),
        }
    }
}

/// Sutherland-Hodgman clip against `(p - origin) . normal <= limit`.
fn clip_against_plane(
    input: &[ClipVertex],
    output: &mut Vec<ClipVertex>,
    origin: Vec3,
    normal: Vec3,
    limit: f32,
) {
    output.clear();
    if input.is_empty() {
        return;
    }
    let mut prev = *input.last().unwrap();
    let mut prev_dist = (prev.position - origin).dot(normal) - limit;
    let mut prev_in = prev_dist <= 0.0;
    for &curr in input {
        let curr_dist = (curr.position - origin).dot(normal) - limit;
        let curr_in = curr_dist <= 0.0;
        if prev_in != curr_in {
            let denom = prev_dist - curr_dist;
            let t = if denom.abs() > 1e-8 {
                (prev_dist / denom).clamp(0.0, 1.0)
            } else {
                0.5
            };
            output.push(prev.lerp(curr, t));
        }
        if curr_in {
            output.push(curr);
        }
        prev = curr;
        prev_dist = curr_dist;
        prev_in = curr_in;
    }
}

fn overlaps(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    a.0.cmple(b.1).all() && b.0.cmple(a.1).all()
}

fn moved_bounds(pose: Pose, (min, max): (Vec3, Vec3)) -> (Vec3, Vec3) {
    let bounds = pose.bounds(physics_api::Bounds { min, max });
    (bounds.min, bounds.max)
}

/// Computes `(tint, added_glow)` for a part at `pose`, matching `Scene::draws`.
pub(crate) fn part_lighting(lit: Option<&Lit>, pose: Pose, air: &map_build::Air) -> (Vec3, Vec3) {
    let lit = lit.filter(|_| pose != Pose::HOME);
    lit.map_or((Vec3::ONE, Vec3::ZERO), |lit| lit.at(pose, air))
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_visibility::Areas;

    fn quad_part(min_x: f32, max_x: f32, min_z: f32, max_z: f32, mover: Option<usize>) -> Part {
        let v = |x, z, lu, lv| Vertex {
            position: [x, 0.0, z],
            normal: [0.0, -1.0, 0.0],
            uv: [x, z],
            light_uv: [lu, lv],
        };
        Part {
            mover,
            water: None,
            texture: 3,
            page: 0,
            areas: Areas::default(),
            vertices: vec![
                v(min_x, min_z, 0.0, 0.0),
                v(max_x, min_z, 1.0, 0.0),
                v(max_x, max_z, 1.0, 1.0),
                v(min_x, max_z, 0.0, 1.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }

    #[test]
    fn mark_clips_cleanly_to_wall_edges_and_interpolates_light_uv() {
        let part = quad_part(0.0, 1.0, 0.0, 1.0, None);
        let bounds = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 1.0));
        // Mark centered right on the right edge (x = 1.0) of a 1x1 wall: only the left half fits.
        let clipped = clip_mark(
            Vec3::new(1.0, 0.0, 0.5),
            Vec3::NEG_Y,
            1.0,
            0.0,
            None,
            [(0, &part, bounds)],
        );
        assert_eq!(clipped.primary_texture, Some(3));
        assert_eq!(clipped.pieces.len(), 1);
        let piece = &clipped.pieces[0];
        assert!(!piece.indices.is_empty());
        for v in &piece.vertices {
            assert!(v.position[0] >= 0.499 && v.position[0] <= 1.001);
            assert!(v.position[2] >= -0.001 && v.position[2] <= 1.001);
            // Offset along -Y by SURFACE_OFFSET.
            assert!((v.position[1] + SURFACE_OFFSET).abs() < 1e-5);
            // Light UV interpolates with x in [0.5, 1.0].
            assert!((v.light_uv[0] - v.position[0]).abs() < 1e-4);
        }
    }

    #[test]
    fn the_surface_below_the_middle_of_a_mark_counts() {
        // A large one, whose own middle is far from the mark, and a small one beside it.
        let large = quad_part(0.0, 40.0, 0.0, 40.0, None);
        let small = Part {
            texture: 5,
            ..quad_part(-1.0, 0.0, 0.0, 1.0, None)
        };
        let bounds = (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 40.0));
        for (x, texture) in [(0.2, 3), (-0.2, 5)] {
            let place = Vec3::new(x, 0.0, 0.5);
            let parts = [(0, &large, bounds), (1, &small, bounds)];
            let clipped = clip_mark(place, Vec3::NEG_Y, 1.0, 0.0, None, parts);
            assert_eq!(clipped.pieces.len(), 2);
            assert_eq!(clipped.primary_texture, Some(texture));
        }
    }

    #[test]
    fn mark_ignores_backfacing_and_other_movers() {
        let wall = quad_part(0.0, 2.0, 0.0, 2.0, None);
        let door = quad_part(0.0, 2.0, 0.0, 2.0, Some(1));
        let bounds = (Vec3::ZERO, Vec3::new(2.0, 0.0, 2.0));
        // Opposite normal produces nothing.
        let back = clip_mark(
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::Y,
            0.5,
            0.0,
            None,
            [(0, &wall, bounds)],
        );
        assert!(back.pieces.is_empty());
        // Targeting mover 1 skips static wall and hits mover 1.
        let on_door = clip_mark(
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::NEG_Y,
            0.5,
            0.0,
            Some(1),
            [(0, &wall, bounds), (1, &door, bounds)],
        );
        assert_eq!(on_door.pieces.len(), 1);
        assert_eq!(on_door.pieces[0].part_index, 1);
    }
}
