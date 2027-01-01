// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the backs of triangles can be seen. Blender asks for both sides of nearly every
//! material, but the backs of a closed surface are inside of it.

use assets::{Mesh, Transparency};
use glam::{DVec3, Vec3};

/// Keeps `both_sides` only for meshes with a triangle whose back people could see: one on a
/// surface that has an edge or is inside out, or one with holes in its picture. The other
/// side of something see-through that is closed stays away too, because the two would
/// cover each other in the wrong order. Where a triangle already has another one for its
/// back, at the same place, the two would flicker.
pub fn leave_out(meshes: &mut [Mesh]) {
    if !meshes.iter().any(|mesh| mesh.both_sides) {
        return;
    }
    let (triangles, places) = welded(meshes);
    let surfaces = Surfaces::of(&triangles, &places);
    let mut sorted: Vec<_> = triangles.iter().copied().map(from_lowest).collect();
    sorted.sort_unstable();
    let has_other = |[a, b, c]: [u32; 3]| sorted.binary_search(&from_lowest([a, c, b])).is_ok();
    let mut at = 0;
    for mesh in meshes {
        let own = at..at + mesh.triangles.len();
        at = own.end;
        if mesh.both_sides {
            let has_holes = mesh.transparency == Transparency::CutOut;
            mesh.both_sides = own.into_iter().any(|triangle| {
                (has_holes || surfaces.shows_back(triangle)) && !has_other(triangles[triangle])
            });
        }
    }
}

/// The same triangle, which faces the same way, with its lowest number first.
fn from_lowest([a, b, c]: [u32; 3]) -> [u32; 3] {
    [[a, b, c], [b, c, a], [c, a, b]]
        .into_iter()
        .min()
        .unwrap_or([a, b, c])
}

/// The triangles of all meshes, with the same number for all points at the same place,
/// and these places. Materials and sharp edges divide points that belong together.
fn welded(meshes: &[Mesh]) -> (Vec<[u32; 3]>, Vec<DVec3>) {
    let points = meshes.iter().flat_map(|mesh| &mesh.points);
    // Adding 0 makes -0 the same as 0.
    let places = points.map(|point| point.position.map(|n| (n + 0.0).to_bits()));
    let mut order: Vec<_> = places.zip(0u32..).collect();
    order.sort_unstable();
    let mut numbers = vec![0; order.len()];
    let mut places = Vec::new();
    for (at, (place, point)) in order.iter().enumerate() {
        if at == 0 || order[at - 1].0 != *place {
            places.push(Vec3::from(place.map(f32::from_bits)).as_dvec3());
        }
        numbers[*point as usize] = places.len() as u32 - 1;
    }
    let mut triangles = Vec::new();
    let mut first = 0;
    for mesh in meshes {
        let number = |corner: u32| numbers[first + corner as usize];
        triangles.extend(mesh.triangles.iter().map(|corners| corners.map(number)));
        first += mesh.points.len();
    }
    (triangles, places)
}

/// Triangles that are connected by their edges.
struct Surfaces {
    /// For each triangle, another one of its surface, or itself. Following them always ends
    /// at the same one, which stands for the surface.
    next: Vec<u32>,
    /// For those that stand for a surface.
    shows_back: Vec<bool>,
}

impl Surfaces {
    fn of(triangles: &[[u32; 3]], places: &[DVec3]) -> Self {
        let mut new = Self {
            next: (0..triangles.len() as u32).collect(),
            shows_back: vec![false; triangles.len()],
        };
        // Each edge with its triangle, and whether it goes from the lower number up.
        let mut edges = Vec::with_capacity(triangles.len() * 3);
        for (&[a, b, c], triangle) in triangles.iter().zip(0u32..) {
            if is_line([a, b, c]) {
                continue;
            }
            let ends = [(a, b), (b, c), (c, a)];
            edges.extend(ends.map(|(a, b)| (a.min(b), a.max(b), triangle, a < b)));
        }
        edges.sort_unstable();
        let mut open = Vec::new();
        for edge in edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            let first = edge[0].2;
            for (.., triangle, _) in &edge[1..] {
                new.connect(first, *triangle);
            }
            // On a closed surface, each edge belongs to one triangle in each direction.
            if edge.iter().filter(|edge| edge.3).count() * 2 != edge.len() {
                open.push(first);
            }
        }
        drop(edges);

        // Six times what is inside, added up from a corner of the surface.
        // With the same without signs, which tells how much rounding can change.
        let mut volumes = vec![(0.0, 0.0); triangles.len()];
        for (&corners, triangle) in triangles.iter().zip(0u32..) {
            let surface = new.find(triangle) as usize;
            let from = places[triangles[surface][0] as usize];
            let [a, b, c] = corners.map(|corner| places[corner as usize] - from);
            let volume = a.dot(b.cross(c));
            volumes[surface].0 += volume;
            volumes[surface].1 += volume.abs();
        }
        for (shows, (volume, size)) in new.shows_back.iter_mut().zip(volumes) {
            // Nothing is inside of a sheet with triangles for both of its sides.
            *shows = volume < size * -1e-9;
        }
        for triangle in open {
            let surface = new.find(triangle) as usize;
            new.shows_back[surface] = true;
        }
        for (corners, shows) in triangles.iter().zip(&mut new.shows_back) {
            // Nobody sees those from any side, and they are connected to nothing.
            *shows &= !is_line(*corners);
        }
        // From here on, one step is enough.
        for triangle in 0..triangles.len() as u32 {
            new.next[triangle as usize] = new.find(triangle);
        }
        new
    }

    fn shows_back(&self, triangle: usize) -> bool {
        self.shows_back[self.next[triangle] as usize]
    }

    /// The triangle that stands for the surface of this one.
    fn find(&mut self, mut triangle: u32) -> u32 {
        loop {
            let next = self.next[triangle as usize];
            if next == triangle {
                return triangle;
            }
            // Makes the way shorter for the next time.
            let after = self.next[next as usize];
            self.next[triangle as usize] = after;
            triangle = after;
        }
    }

    fn connect(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        self.next[a.max(b) as usize] = a.min(b);
    }
}

/// Whether two corners are at the same place. Without the triangle, each edge still has as
/// many in both directions as before.
fn is_line([a, b, c]: [u32; 3]) -> bool {
    a == b || b == c || c == a
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strip of triangles that is as long as a source may be, in the worst order.
    #[test]
    fn a_large_surface_does_not_take_forever() {
        let count = 1_000_000u32;
        let places: Vec<_> = (0..count + 2).map(|i| DVec3::splat(f64::from(i))).collect();
        let mut triangles: Vec<_> = (0..count).map(|i| [i, i + 1, i + 2]).collect();
        triangles.sort_by_key(|[first, ..]| first.reverse_bits());
        let surfaces = Surfaces::of(&triangles, &places);
        assert!(surfaces.next.iter().all(|next| *next == 0));
        assert!(surfaces.shows_back(0));
    }
}
