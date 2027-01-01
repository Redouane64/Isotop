// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where on the pieces of a map light is calculated.

use crate::pieces::{self, Frame, Piece};
use crate::rays::{Part, Rays};
use glam::{Vec2, Vec3};
use map_api::Face;
use map_visibility::{Areas, Visibility};
use std::ops::Range;

/// How far above a surface its light is calculated, in metres.
pub const LIFT: f32 = 0.01;

/// Points in rows on a face, counted from the origin of the world, so that faces
/// in the same plane share them. Those of a curved face fit exactly between its
/// edges instead, because the next face is in another plane.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    /// Along the right and the up of a frame.
    pub spacing: Vec2,
    origin: Vec2,
    pub first: [i32; 2],
    pub width: usize,
    pub height: usize,
}

impl Grid {
    /// All points that matter to a shape, when what is between them is blended.
    fn new(corners: &[Vec3], frame: &Frame, origin: Vec2, spacing: Vec2) -> Self {
        let flat = |p: &Vec3| (frame.flat(*p) - origin) / spacing;
        let min = corners.iter().map(flat).fold(Vec2::MAX, Vec2::min);
        let max = corners.iter().map(flat).fold(Vec2::MIN, Vec2::max);
        Self::around(min, max, origin, spacing)
    }

    /// Where the points for a curved face start, and how far apart they are.
    fn fitted(corners: &[Vec3], frame: &Frame, spacing: f32) -> (Vec2, Vec2) {
        let flat = || corners.iter().map(|&p| frame.flat(p));
        let min = flat().fold(Vec2::MAX, Vec2::min);
        let size = flat().fold(Vec2::MIN, Vec2::max) - min;
        let steps = (size / spacing - 0.01).ceil().max(Vec2::ONE);
        // A little more, so that rounding adds no points after the last.
        (min, (size + 1e-3) / steps)
    }

    /// `min` and `max` are counted in points.
    fn around(min: Vec2, max: Vec2, origin: Vec2, spacing: Vec2) -> Self {
        let min = min.floor();
        let size = (max.ceil() - min).max(Vec2::ONE);
        Self {
            spacing,
            origin,
            first: [min.x as i32, min.y as i32],
            width: size.x as usize + 1,
            height: size.y as usize + 1,
        }
    }

    pub fn count(&self) -> usize {
        self.width * self.height
    }
}

/// Points further apart than those of a grid, for light that changes more slowly.
/// Places are counted in points of that grid, from its origin.
#[derive(Clone, Copy)]
pub struct Coarse {
    pub grid: Grid,
    /// Each point stands for `step` by `step` of the others.
    pub step: usize,
}

impl Coarse {
    fn new(fine: &Grid, step: usize) -> Self {
        let from_origin = |n: i32| (n as f32 - (step as f32 - 1.0) / 2.0) / step as f32;
        let [left, bottom] = fine.first;
        let (right, top) = (
            left + fine.width as i32 - 1,
            bottom + fine.height as i32 - 1,
        );
        let min = Vec2::new(from_origin(left), from_origin(bottom));
        let max = Vec2::new(from_origin(right), from_origin(top));
        let grid = Grid::around(min, max, fine.origin, fine.spacing * step as f32);
        Self { grid, step }
    }

    /// Where one of its points is.
    pub fn place(&self, x: usize, y: usize) -> Vec2 {
        let [left, bottom] = self.grid.first;
        let index = Vec2::new((left + x as i32) as f32, (bottom + y as i32) as f32);
        index * self.step as f32 + (self.step as f32 - 1.0) / 2.0
    }

    /// Where a place falls, counted in its own points from the first.
    pub fn locate(&self, place: Vec2) -> Vec2 {
        let step = self.step as f32;
        (place - (step - 1.0) / 2.0) / step - Vec2::from(self.grid.first.map(|n| n as f32))
    }

    /// Its light at a place, from the points around.
    pub fn blend(&self, lights: &[Vec3], place: Vec2) -> Vec3 {
        let Grid { width, height, .. } = self.grid;
        let last = Vec2::new((width - 1) as f32, (height - 1) as f32);
        let at = self.locate(place).clamp(Vec2::ZERO, last);
        let (left, bottom) = (at.x as usize, at.y as usize);
        let (right, top) = ((left + 1).min(width - 1), (bottom + 1).min(height - 1));
        let part = at - at.floor();
        let row = |y: usize| {
            let start = y * width;
            lights[start + left].lerp(lights[start + right], part.x)
        };
        row(bottom).lerp(row(top), part.y)
    }
}

/// A piece with its points.
pub struct Sheet {
    pub piece: Piece,
    pub frame: Frame,
    /// Of its plane.
    pub distance: f32,
    pub grid: Grid,
    /// Where its light is calculated.
    pub areas: Areas,
    /// The direction inwards and the place along it, of each edge.
    edges: Vec<(Vec3, f32)>,
    /// Of its face, the corners and where the surface seems to face there. Empty
    /// if it is flat.
    curve: Vec<(Vec3, Vec3)>,
    /// The points for the light of lamps other than the sun.
    pub lamps: Coarse,
    /// The points for bounced light.
    pub bounced: Coarse,
}

impl Sheet {
    /// `spacing` is that of `grid`, `lamps` and `bounced`.
    pub fn new(
        piece: Piece,
        face: &Face,
        [spacing, lamps, bounced]: [f32; 3],
        visibility: &Visibility,
    ) -> Self {
        let frame = Frame::new(face.plane.normal);
        let step = |apart: f32| ((apart / spacing) - 0.01).ceil().max(1.0) as usize;
        let (origin, apart) = match face.normals() {
            [] => (Vec2::ZERO, Vec2::splat(spacing)),
            _ => Grid::fitted(face.corners(), &frame, spacing),
        };
        let grid = Grid::new(&piece.corners, &frame, origin, apart);
        let curve = face.corners().iter().copied();
        let next = piece.corners.iter().cycle().skip(1);
        let edges = piece.corners.iter().zip(next).map(|(&a, &b)| {
            let inward = frame.normal.cross(b - a).normalize_or_zero();
            (inward, inward.dot(a))
        });
        let plane = frame.normal * (face.plane.distance + LIFT);
        let [left, bottom] = grid.first.map(|n| n as f32 - 1.0);
        let (right, top) = (
            left + grid.width as f32 + 1.0,
            bottom + grid.height as f32 + 1.0,
        );
        // All of its points, and a little more, just above the plane.
        let around = [(left, bottom), (right, bottom), (right, top), (left, top)].map(|(x, y)| {
            let at = Vec2::new(x, y) * apart + origin;
            plane + frame.right * at.x + frame.up * at.y
        });
        let areas = visibility.areas_of(&piece.corners);
        Self {
            areas: areas.or(&visibility.areas_of(&around)),
            edges: edges.collect(),
            curve: curve.zip(face.normals().iter().copied()).collect(),
            lamps: Coarse::new(&grid, step(lamps)),
            bounced: Coarse::new(&grid, step(bounced)),
            grid,
            distance: face.plane.distance,
            piece,
            frame,
        }
    }

    /// The points for the light of the sun.
    pub fn fine(&self) -> Coarse {
        Coarse {
            grid: self.grid,
            step: 1,
        }
    }

    /// Where a position on the face falls, counted in points of `grid` from the
    /// first.
    pub fn locate(&self, p: Vec3) -> Vec2 {
        self.place(p) - Vec2::from(self.grid.first.map(|n| n as f32))
    }

    /// The same from the origin.
    pub fn place(&self, p: Vec3) -> Vec2 {
        (self.frame.flat(p) - self.grid.origin) / self.grid.spacing
    }

    /// A place on the face, counted in points of `grid` from the origin.
    pub fn position(&self, at: Vec2) -> Vec3 {
        let at = at * self.grid.spacing + self.grid.origin;
        let Frame { right, up, normal } = self.frame;
        normal * self.distance + right * at.x + up * at.y
    }

    /// Where the surface seems to face at a place on it. Between the corners of a
    /// curved face this changes smoothly, and on an edge it depends only on the two
    /// ends, so the next face agrees.
    pub fn facing(&self, place: Vec3) -> Vec3 {
        let normal = self.frame.normal;
        if self.curve.is_empty() {
            return normal;
        }
        let count = self.curve.len();
        let corner = |i: usize| self.curve[i % count].0;
        let area = |a: Vec3, b: Vec3, c: Vec3| normal.dot((b - a).cross(c - a)).max(1e-7);
        // The coordinates of Wachspress. Beyond an edge, they are nearly those on it.
        let sum: Vec3 = (0..count)
            .map(|i| {
                let (before, at, after) = (corner(i + count - 1), corner(i), corner(i + 1));
                let share = area(before, at, after) / area(place, before, at);
                self.curve[i].1 * (share / area(place, at, after))
            })
            .sum();
        sum.try_normalize().unwrap_or(normal)
    }

    /// The edges of the piece, counter-clockwise.
    pub fn sides(&self) -> impl Iterator<Item = (Vec3, Vec3)> {
        let corners = self.piece.corners.iter().copied();
        corners.clone().zip(corners.cycle().skip(1))
    }

    /// Moves a place on the plane to just inside the edges of the piece.
    fn pull_inside(&self, place: Vec3) -> Vec3 {
        let mut p = place;
        for (inward, distance) in &self.edges {
            p += inward * (LIFT - (inward.dot(p) - distance)).max(0.0);
        }
        // Between edges that are very close together there is no such place.
        if self.outside(p) > 0.0 {
            let corners = &self.piece.corners;
            p = corners.iter().sum::<Vec3>() / corners.len() as f32;
        }
        p
    }

    /// Points for bounced light with the same spot are calculated only once. This is about
    /// how much one of them counts, if `spot` returned this for its place.
    pub fn share(&self, place: Vec2, spot: Vec3) -> f64 {
        let lift = self.frame.normal * LIFT;
        let place = self.position(place);
        if spot == place + lift {
            // Beyond the edges, it is one of the next sheet.
            return if self.outside(place) > 0.0 { 0.0 } else { 1.0 };
        }
        // It moved to an edge. In small pieces, many go to the same place there.
        let Grid { width, height, .. } = self.bounced.grid;
        let facing = self.facing(place);
        let places = (0..width * height).map(|i| self.bounced.place(i % width, i / width));
        let others = places.map(|other| self.position(other));
        let same = others.filter(|&other| {
            self.pull_inside(other) + lift == spot && self.facing(other) == facing
        });
        let same = same.count();
        1.0 / same.max(1) as f64
    }

    /// How far a place on the plane is outside of the piece. Negative inside.
    pub fn outside(&self, place: Vec3) -> f32 {
        let edges = self.edges.iter();
        let outside = edges.map(|(inward, distance)| distance - inward.dot(place));
        outside.fold(f32::MIN, f32::max)
    }

    /// Where a point of `grid` is.
    pub fn fine_place(&self, point: usize) -> Vec2 {
        self.fine()
            .place(point % self.grid.width, point / self.grid.width)
    }

    /// The box around everything between two places of the grid.
    pub fn bounds(&self, low: Vec2, high: Vec2) -> (Vec3, Vec3) {
        let corners = [
            low,
            Vec2::new(high.x, low.y),
            high,
            Vec2::new(low.x, high.y),
        ];
        pieces::bounds(&corners.map(|place| self.position(place)))
    }

    /// Where to calculate the light that counts for a place on the plane. That is
    /// just above it, if the surface goes on there without anything in between,
    /// or else at the nearest edge of the piece. `None` if a shape covers it.
    /// `doors` only keep it on its side.
    pub fn spot(&self, solid: &Part, doors: &Rays, place: Vec3, work: &mut u64) -> Option<Vec3> {
        let lift = self.frame.normal * LIFT;
        let near = self.pull_inside(place);
        if near != place
            && self.piece.mover.is_none()
            && solid.has(place - lift, work)
            && !solid.is_blocked(near + lift, place + lift, work)
            && (doors.is_empty() || !doors.is_blocked(near + lift, place + lift, work))
        {
            return Some(place + lift);
        }
        let spot = near + lift;
        (!solid.has(spot, work)).then_some(spot)
    }
}

/// Finds the sheets of one face by place, because walls can cut a floor into
/// hundreds.
pub struct OfFace {
    /// `None` if there are only a few.
    squares: Option<(Frame, Grid)>,
    /// The sheets in each square, row by row.
    sheets: Vec<Vec<usize>>,
}

/// The width of a square in metres, or that of this many points if it is more.
/// Otherwise a huge face would have far more squares than points.
const SQUARE: f32 = 4.0;
const SQUARE_POINTS: f32 = 8.0;

impl OfFace {
    /// `range` says which of the sheets they are.
    pub fn new(sheets: &[Sheet], range: Range<usize>) -> Self {
        if range.len() < 4 {
            return Self {
                squares: None,
                sheets: vec![range.collect()],
            };
        }
        let frame = sheets[range.start].frame;
        let corners = sheets[range.clone()].iter().flat_map(|s| &s.piece.corners);
        let corners: Vec<Vec3> = corners.copied().collect();
        let square = SQUARE.max(sheets[range.start].grid.spacing.max_element() * SQUARE_POINTS);
        let all = Grid::new(&corners, &frame, Vec2::ZERO, Vec2::splat(square));
        let mut found = vec![Vec::new(); all.count()];
        for i in range {
            let part = Grid::new(
                &sheets[i].piece.corners,
                &frame,
                Vec2::ZERO,
                Vec2::splat(square),
            );
            let start = |axis: usize| (part.first[axis] - all.first[axis]) as usize;
            for y in start(1)..start(1) + part.height {
                for x in start(0)..start(0) + part.width {
                    found[y * all.width + x].push(i);
                }
            }
        }
        Self {
            squares: Some((frame, all)),
            sheets: found,
        }
    }

    /// Those that may have a place.
    pub fn near(&self, place: Vec3) -> &[usize] {
        let Some((frame, all)) = &self.squares else {
            return &self.sheets[0];
        };
        let at = |axis: usize, along: Vec3, size: usize| {
            let square = (along.dot(place) / all.spacing.x).floor() as i32 - all.first[axis];
            (square.max(0) as usize).min(size - 1)
        };
        let (x, y) = (at(0, frame.right, all.width), at(1, frame.up, all.height));
        &self.sheets[y * all.width + x]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_face_is_not_divided_into_too_many_squares() {
        let text = "isotope-map 1\nspawn at 0 0 0\nbox min -999 -999 -1 max 999 999 0 texture a";
        let map = map_text::parse(text.as_bytes()).unwrap();
        let visibility = Visibility::new(&map, &[]);
        let faces = map.brushes[0].faces();
        let index = faces.iter().position(|f| f.plane.normal == Vec3::Z);
        let index = index.unwrap();
        let frame = Frame::new(Vec3::Z);
        let corners = faces[index].corners().to_vec();
        let sheets: Vec<Sheet> = crate::pieces::tiles(corners, &frame, 500.0)
            .into_iter()
            .map(|corners| Piece {
                mover: None,
                brush: 0,
                face: index,
                corners,
                under: None,
            })
            .map(|piece| Sheet::new(piece, &faces[index], [30.0; 3], &visibility))
            .collect();
        let squares = OfFace::new(&sheets, 0..sheets.len());
        let points: usize = sheets.iter().map(|sheet| sheet.grid.count()).sum();
        assert!(squares.sheets.len() < points, "{points}");
        // They still find the right one.
        for place in [Vec3::ZERO, Vec3::new(-998.0, 998.0, 0.0)] {
            let near = squares.near(place).iter();
            assert!(near.clone().any(|i| sheets[*i].outside(place) <= 0.0));
        }
    }
}
