// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Cuts the faces of a map into pieces that each get a lightmap of their own.
//!
//! Between two points of a lightmap, a renderer blends their light. Where a wall
//! stands on a floor, that would let light through under the wall. So the floor
//! is cut along every shape that stands on it, and what the shape hides is left
//! out. Thick shapes count too, because two of them can meet at a corner, and
//! small ones, because many of them can make a wall.

use crate::rays::Rays;
use glam::{Vec2, Vec3};
use map_api::Brush;
use std::ops::Range;

/// How close a shape must be to a face to touch it.
pub const TOUCH: f32 = 0.002;
/// Closer corners become one.
const SAME: f32 = 2e-4;
/// Smaller pieces, in square metres, are not worth a cut.
const NO_AREA: f32 = 1e-5;
/// A crowded map has faces that are not cut everywhere.
const MAX_OF_FACE: usize = 1024;
const MAX_CUTS: usize = 2_000_000;

/// A flat convex shape.
#[derive(Clone, Debug)]
pub struct Piece {
    /// Index into `Map::movers`, or `None` for what never moves.
    pub mover: Option<usize>,
    /// Counted through the shapes of the map, then those of all movers, and then
    /// the waters.
    pub brush: usize,
    /// Of its brush.
    pub face: usize,
    /// Counter-clockwise.
    pub corners: Vec<Vec3>,
    /// The door that stands on it where the map puts it, as a position in `Scene::doors`.
    pub under: Option<usize>,
}

/// The directions along a face. Faces in the same plane have the same ones, and
/// with them the same points where light is calculated.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub right: Vec3,
    pub up: Vec3,
    pub normal: Vec3,
}

impl Frame {
    pub fn new(normal: Vec3) -> Self {
        let along = if normal.z.abs() > 0.9 {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let right = along.cross(normal).normalize();
        Self {
            right,
            up: normal.cross(right),
            normal,
        }
    }

    /// How far a place is along the plane, to the right and up.
    pub fn flat(&self, place: Vec3) -> Vec2 {
        Vec2::new(self.right.dot(place), self.up.dot(place))
    }
}

/// How much work cutting may still be, for a whole map.
pub struct Cuts(usize);

impl Default for Cuts {
    fn default() -> Self {
        Self(MAX_CUTS)
    }
}

/// The parts of a flat shape, such as a face, that shapes standing on it leave
/// open. `brush` is the one that it belongs to. `solid` are
/// the shapes in `rays`, which hide what is behind them.
pub fn open_parts(
    corners: &[Vec3],
    normal: Vec3,
    brush: usize,
    solid: &[(usize, &Brush)],
    rays: &Rays,
    cuts: &mut Cuts,
) -> Vec<Vec<Vec3>> {
    let mut open = vec![corners.to_vec()];
    let (min, max) = bounds(corners);
    if cuts.0 == 0 {
        return open;
    }
    let mut near = rays.near(min - TOUCH, max + TOUCH);
    // The largest come first. If there are too many, long walls matter most.
    let size = |i: usize| {
        let (min, max) = solid[i].1.bounds();
        (max - min).max_element()
    };
    near.sort_by(|&a, &b| size(b).total_cmp(&size(a)));
    cuts.0 = cuts.0.saturating_sub(near.len());
    for (index, cover) in near.into_iter().map(|i| solid[i]) {
        if index == brush {
            continue;
        }
        let Some(sides) = covered(cover, corners[0], normal) else {
            continue;
        };
        if open.len() >= MAX_OF_FACE || cuts.0 == 0 {
            break;
        }
        cuts.0 = cuts.0.saturating_sub(sides.len());
        if area(&inside(corners, &sides), normal) < NO_AREA {
            continue;
        }
        open = outside(open, &sides, normal, cuts);
    }
    open
}

/// The sides of a shape that stands on a face, or `None` if it does not touch its plane.
/// Behind all of them, both the face and what is just above it are covered.
pub fn covered(cover: &Brush, corner: Vec3, normal: Vec3) -> Option<Vec<(Vec3, f32)>> {
    let mut sides: Vec<(Vec3, f32)> = Vec::new();
    for side in cover.faces() {
        let (along, distance) = (side.plane.normal, side.plane.distance);
        let slope = along.dot(normal);
        let distance = distance - slope.max(0.0) * TOUCH;
        if slope.abs() < 0.9999 {
            sides.push((along, distance));
        } else if along.dot(corner) >= distance + SAME {
            // It runs along the face, so it covers all of it or nothing.
            return None;
        }
    }
    Some(sides)
}

/// What is left of flat parts without what is behind all of the planes.
pub fn outside(
    parts: Vec<Vec<Vec3>>,
    sides: &[(Vec3, f32)],
    normal: Vec3,
    cuts: &mut Cuts,
) -> Vec<Vec<Vec3>> {
    let mut next = Vec::new();
    for part in parts {
        let is_enough = next.len() >= MAX_OF_FACE || cuts.0 == 0;
        cuts.0 = cuts.0.saturating_sub(sides.len());
        if is_enough || area(&inside(&part, sides), normal) < NO_AREA {
            next.push(part);
            continue;
        }
        let mut left = part;
        for &(side, distance) in sides {
            let (outside, inside) = cut(&left, side, distance);
            if area(&outside, normal) >= NO_AREA {
                next.push(outside);
            }
            left = inside;
        }
    }
    next
}

/// What is behind all of the planes.
pub fn inside(part: &[Vec3], sides: &[(Vec3, f32)]) -> Vec<Vec3> {
    let mut left = part.to_vec();
    for &(normal, distance) in sides {
        left = cut(&left, normal, distance).1;
    }
    left
}

/// Cuts a part along lines that are `distance` apart, so that none needs a larger
/// lightmap.
pub fn tiles(part: Vec<Vec3>, frame: &Frame, distance: f32) -> Vec<Vec<Vec3>> {
    let mut parts = vec![part];
    for along in [frame.right, frame.up] {
        let mut next = Vec::new();
        for mut rest in parts {
            if rest.is_empty() {
                continue;
            }
            let places = || rest.iter().map(|&p| along.dot(p) / distance);
            let first = places().fold(f32::MAX, f32::min).floor() as i32 + 1;
            let last = places().fold(f32::MIN, f32::max).ceil() as i32;
            for line in first..last {
                let (after, before) = cut(&rest, along, line as f32 * distance);
                next.push(before);
                rest = after;
            }
            next.push(rest);
        }
        parts = next;
    }
    parts.retain(|part| area(part, frame.normal) >= NO_AREA);
    parts
}

/// The parts of a convex shape in front of a plane and behind it. One without
/// corners is empty.
fn cut(part: &[Vec3], normal: Vec3, distance: f32) -> (Vec<Vec3>, Vec<Vec3>) {
    let height = |p: Vec3| {
        let height = normal.dot(p) - distance;
        if height.abs() < SAME / 2.0 {
            0.0
        } else {
            height
        }
    };
    let (mut front, mut back) = (Vec::new(), Vec::new());
    for (a, b) in edges(part) {
        let (from, to) = (height(a), height(b));
        if from >= 0.0 {
            front.push(a);
        }
        if from <= 0.0 {
            back.push(a);
        }
        if from * to < 0.0 {
            // Whichever way the edge goes, it is cut at the same place.
            let crossing = match from < to {
                true => a + (b - a) * (from / (from - to)),
                false => b + (a - b) * (to / (to - from)),
            };
            front.push(crossing);
            back.push(crossing);
        }
    }
    // What only touches the plane is flat.
    let has = |part: &[Vec3], side: f32| part.iter().any(|&p| height(p) * side > 0.0);
    if !has(&front, 1.0) {
        front.clear();
    }
    if !has(&back, -1.0) {
        back.clear();
    }
    (front, back)
}

fn edges(corners: &[Vec3]) -> impl Iterator<Item = (Vec3, Vec3)> {
    let next = corners.iter().cycle().skip(1);
    corners.iter().copied().zip(next.copied())
}

pub fn area(corners: &[Vec3], normal: Vec3) -> f32 {
    let Some((&first, rest)) = corners.split_first() else {
        return 0.0;
    };
    let triangles = rest.windows(2);
    triangles
        .map(|p| normal.dot((p[0] - first).cross(p[1] - first)) / 2.0)
        .sum()
}

pub fn bounds(corners: &[Vec3]) -> (Vec3, Vec3) {
    let all = || corners.iter().copied();
    (
        all().fold(Vec3::MAX, Vec3::min),
        all().fold(Vec3::MIN, Vec3::max),
    )
}

/// Closes the gaps between the pieces of each brush: where the corner of one lies
/// on the edge of another, the other gets that corner too. Otherwise a renderer
/// would leave out some pixels between them.
pub fn join(pieces: &mut [Piece]) {
    for pieces in pieces.chunk_by_mut(|a, b| a.brush == b.brush) {
        let mut corners = Corners::default();
        for piece in &mut *pieces {
            for corner in &mut piece.corners {
                *corner = corners.add(*corner);
            }
            piece.corners.dedup();
            if piece.corners.first() == piece.corners.last() {
                piece.corners.pop();
            }
        }
        for piece in &mut *pieces {
            let old = std::mem::take(&mut piece.corners);
            for (a, b) in edges(&old) {
                piece.corners.push(a);
                corners.between(a, b, &mut piece.corners);
            }
        }
    }
}

/// Corners in the order of `x`.
#[derive(Default)]
struct Corners(Vec<Vec3>);

impl Corners {
    /// Those with an `x` from `low` to `high`, and some room for rounding.
    fn range(&self, low: f32, high: f32) -> Range<usize> {
        let start = self.0.partition_point(|p| p.x < low - SAME);
        start..self.0.partition_point(|p| p.x <= high + SAME)
    }

    /// Returns the corner that is already at this place, if there is one.
    fn add(&mut self, corner: Vec3) -> Vec3 {
        let mut near = self.0[self.range(corner.x, corner.x)].iter();
        if let Some(&old) = near.find(|p| p.distance_squared(corner) < SAME * SAME) {
            return old;
        }
        let place = self.0.partition_point(|p| p.x < corner.x);
        self.0.insert(place, corner);
        corner
    }

    /// Adds those that lie on an edge to a list, from its start to its end.
    fn between(&self, a: Vec3, b: Vec3, list: &mut Vec<Vec3>) {
        let (along, length) = ((b - a).normalize_or_zero(), a.distance(b));
        let near = &self.0[self.range(a.x.min(b.x), a.x.max(b.x))];
        let mut on_edge: Vec<(f32, Vec3)> = Vec::new();
        for &p in near {
            let place = along.dot(p - a);
            let is_on_edge = (a + along * place).distance_squared(p) < SAME * SAME;
            if is_on_edge && place > SAME && place < length - SAME {
                on_edge.push((place, p));
            }
        }
        on_edge.sort_by(|a, b| a.0.total_cmp(&b.0));
        list.extend(on_edge.into_iter().map(|(_, p)| p));
    }
}

/// Triangles for a convex outline, which can have corners in the middle of an
/// edge. They all start at the same corner, which may be a new one at the end.
pub fn triangles(corners: &mut Vec<Vec3>) -> Vec<[u32; 3]> {
    let count = corners.len();
    let is_bent = |i: usize| {
        let [a, b, c] = [i + count - 1, i, i + 1].map(|i| corners[i % count]);
        let straight = a.distance(b) + b.distance(c) - a.distance(c);
        straight > SAME / 10.0
    };
    let bent: Vec<bool> = (0..count).map(is_bent).collect();
    let has_plain_edges = |i: &usize| bent[(i + 1) % count] && bent[(i + count - 1) % count];
    let first = (0..count).find(|i| bent[*i] && has_plain_edges(i));
    // Without corners on the edges next to it, no triangle is flat.
    let (first, steps) = match first {
        Some(first) => (first, 1..count - 1),
        None => {
            let middle = corners.iter().sum::<Vec3>() / count as f32;
            corners.push(middle);
            (count, 0..count)
        }
    };
    let start = first % count;
    let corner = |step: usize| ((start + step) % count) as u32;
    steps
        .map(|i| [first as u32, corner(i), corner(i + 1)])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn parts(shapes: &str) -> Vec<Vec<Vec3>> {
        let text = "isotope-map 1\nspawn at 0 0 0\nbox min -8 -8 -1 max 8 8 0 texture a\n";
        let map = map_text::parse((text.to_owned() + shapes).as_bytes()).unwrap();
        let solid: Vec<_> = map.brushes.iter().enumerate().collect();
        let faces = map.brushes[0].faces();
        let top = faces.iter().find(|f| f.plane.normal == Vec3::Z).unwrap();
        open_parts(
            top.corners(),
            Vec3::Z,
            0,
            &solid,
            &Rays::new(&map.brushes),
            &mut Cuts::default(),
        )
    }

    fn total(parts: &[Vec<Vec3>]) -> f32 {
        parts.iter().map(|part| area(part, Vec3::Z)).sum()
    }

    #[test]
    fn a_floor_is_cut_along_a_wall_that_touches_it() {
        let halves = parts("box min -8 -0.1 0 max 8 0.1 3 texture a");
        assert_eq!(halves.len(), 2);
        assert!((total(&halves) - 16.0 * 15.8).abs() < 0.01);
        let is_one_side =
            |part: &Vec<Vec3>| part.iter().all(|p| p.y > 0.09) || part.iter().all(|p| p.y < -0.09);
        assert!(halves.iter().all(is_one_side));
        // A wall that ends in the middle of the floor leaves the rest whole.
        let around = parts("box min -2 -0.1 0 max 8 0.1 3 texture a turn 20");
        assert!((total(&around) - (256.0 - 2.0)).abs() < 0.01);
        let above = parts("box min -8 -0.1 0.01 max 8 0.1 3 texture a");
        assert_eq!(total(&above), 256.0);
    }

    /// Nothing visible is lost: under a wall that leans over the floor, the floor
    /// goes on.
    #[test]
    fn only_what_is_covered_is_left_out() {
        let ramp = parts("wedge min 0 -8 0 max 1 8 1 texture a rises +x");
        assert!((total(&ramp) - 15.0 * 16.0).abs() < 0.05);
    }

    #[test]
    fn many_walls_make_no_more_pieces_than_allowed() {
        let walls: String = (0..3000)
            .map(|i| {
                let (x, y) = ((i % 60) as f32 / 4.0 - 7.0, (i / 60) as f32 / 4.0 - 7.0);
                let turn = i * 37 % 90;
                format!(
                    "box min {x} {y} 0 max {} {} 1 texture a turn {turn}\n",
                    x + 0.5,
                    y + 0.05
                )
            })
            .collect();
        let count = parts(&walls).len();
        assert!((MAX_OF_FACE..MAX_OF_FACE * 2).contains(&count), "{count}");
    }

    #[test]
    fn pieces_fit_together_without_gaps() {
        let floor = parts(
            "box min -8 -0.1 0 max 8 0.1 3 texture a turn 13\n\
             box min -0.1 -3 0 max 0.1 8 3 texture a turn 41\n\
             box min 1 1 0 max 2 2 1 texture a turn 5",
        );
        let frame = Frame::new(Vec3::Z);
        let floor = floor.into_iter().flat_map(|part| tiles(part, &frame, 3.0));
        let mut pieces: Vec<Piece> = floor
            .map(|corners| Piece {
                mover: None,
                brush: 0,
                face: 0,
                under: None,
                corners,
            })
            .collect();
        assert!(pieces.len() > 40, "{}", pieces.len());
        let before: f32 = pieces.iter().map(|p| area(&p.corners, Vec3::Z)).sum();
        join(&mut pieces);
        // Every edge inside the floor belongs to two triangles, once in each
        // direction.
        let mut uses: HashMap<[[u32; 3]; 2], i32> = HashMap::new();
        let mut after = 0.0;
        for piece in &mut pieces {
            let triangles = triangles(&mut piece.corners);
            assert!(triangles.iter().all(|t| t[0] == triangles[0][0]));
            for triangle in triangles {
                let t = triangle.map(|i| piece.corners[i as usize]);
                let size = area(&t, Vec3::Z);
                assert!(size > 0.0, "{t:?}");
                after += size;
                for (a, b) in edges(&t) {
                    let key = |p: Vec3| p.to_array().map(f32::to_bits);
                    *uses.entry([key(a), key(b)]).or_default() += 1;
                    *uses.entry([key(b), key(a)]).or_default() -= 1;
                }
            }
        }
        assert!((before - after).abs() < 0.01, "{before} {after}");
        let mut alone = 0.0;
        for ([a, b], count) in &uses {
            let [a, b] = [a, b].map(|p| Vec3::from(p.map(f32::from_bits)));
            assert!(count.abs() <= 1);
            if *count == 1 {
                alone += a.distance(b);
            }
        }
        // The rest are the edges of the floor and of what stands on it.
        assert!((100.0..140.0).contains(&alone), "{alone}");
    }
}
