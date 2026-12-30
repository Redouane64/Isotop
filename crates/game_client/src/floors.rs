// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds the floors above and below a place, for the light on players.

use box_tree::BoxTree;
use glam::Vec3;
use map_build::Part;
use render_api::Vertex;

/// The triangles that face up and never move.
pub(crate) struct Floors {
    /// The position of a part, and of a triangle in it.
    triangles: Vec<(u32, u32)>,
    places: BoxTree,
}

impl Floors {
    pub fn new<'a>(parts: impl Iterator<Item = &'a Part>) -> Self {
        let (mut triangles, mut boxes) = (Vec::new(), Vec::new());
        for (i, part) in parts.enumerate().filter(|(_, part)| part.mover.is_none()) {
            for (j, triangle) in part.indices.as_chunks::<3>().0.iter().enumerate() {
                let corner = |i: u32| {
                    let Vertex { position, .. } = part.vertices[i as usize];
                    Vec3::from(position)
                };
                let [a, b, c] = triangle.map(corner);
                if shares([a, b, c], a).is_some() {
                    triangles.push((i as u32, j as u32));
                    boxes.push((a.min(b).min(c), a.max(b).max(c)));
                }
            }
        }
        let places = BoxTree::new(boxes);
        Self { triangles, places }
    }

    /// Everything that can be right above or below a point, in the order of the
    /// parts and their triangles. Some of it may be beside the point.
    pub fn near(&self, at: Vec3) -> impl Iterator<Item = (usize, usize)> {
        let near = |z| at.with_z(z);
        let found = self
            .places
            .near(near(f32::NEG_INFINITY), near(f32::INFINITY));
        found.into_iter().map(|i| {
            let (part, triangle) = self.triangles[i];
            (part as usize, triangle as usize)
        })
    }
}

/// How much a point above or below a triangle that faces up belongs to each
/// corner. `None` for one beside it.
pub(crate) fn shares(corners: [Vec3; 3], at: Vec3) -> Option<Vec3> {
    let [a, b, c] = corners.map(|corner| (corner - at).truncate());
    let areas = Vec3::new(b.perp_dot(c), c.perp_dot(a), a.perp_dot(b));
    let whole = areas.element_sum();
    (whole > 0.0 && areas.min_element() >= 0.0).then(|| areas / whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bumpy ground with holes, and boards over it that face up, down or
    /// sideways. Most corners are whole numbers, so many triangles share them.
    #[test]
    fn it_misses_no_floor() {
        let mut random = 1u64;
        let mut number = |most: u64| {
            random = random
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (random >> 33) % most
        };
        let mut parts = Vec::new();
        for i in 0..12 {
            let mut vertices = Vec::new();
            for _ in 0..300 {
                let (x, y) = (number(40) as f32, number(40) as f32);
                for _ in 0..3 {
                    let by = [number(5), number(5), number(9)].map(|n| n as f32);
                    vertices.push(Vertex {
                        position: [x + by[0], y + by[1], by[2]],
                        uv: [0.0; 2],
                        light_uv: [0.0; 2],
                    });
                }
            }
            parts.push(Part {
                mover: (i % 4 == 3).then_some(0),
                water: None,
                texture: 0,
                page: 0,
                areas: Default::default(),
                indices: (0..vertices.len() as u32).collect(),
                vertices,
            });
        }
        let floors = Floors::new(parts.iter());
        let mut total = 0;
        for i in 0..2000 {
            let part = if i % 2 == 0 { 1.0 } else { 0.37 };
            let at = Vec3::new(number(45) as f32, number(45) as f32, 3.0) * part;
            let is_hit = |&(part, triangle): &(usize, usize)| {
                let part: &Part = &parts[part];
                let triangle = part.indices.as_chunks::<3>().0[triangle];
                let corners = triangle.map(|i| part.vertices[i as usize].position.into());
                shares(corners, at).is_some()
            };
            let fixed = (0..parts.len()).filter(|part| parts[*part].mover.is_none());
            let all = fixed.flat_map(|part| (0..100 * 3).map(move |triangle| (part, triangle)));
            let slowly: Vec<_> = all.filter(is_hit).collect();
            total += slowly.len();
            assert!(floors.near(at).count() < 100);
            assert!(floors.near(at).filter(is_hit).eq(slowly));
        }
        assert!(total > 2000, "{total}");
    }
}
