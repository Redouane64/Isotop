// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where on the pieces of a map light is calculated.

use crate::pieces::{Frame, Piece};
use crate::rays::Rays;
use glam::{Vec2, Vec3};
use map_api::Face;
use map_visibility::{Areas, Visibility};
use std::ops::Range;

/// How far above a surface its light is calculated, in metres.
pub const LIFT: f32 = 0.01;
/// Points for bounced light are at least this far apart, because it changes
/// slowly.
pub const BOUNCE_SPACING: f32 = 0.5;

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

    /// The same points, for a grid where each stands for `step` by `step` of these.
    fn coarser(&self, step: usize) -> Self {
        let from_origin = |n: i32| (n as f32 - (step as f32 - 1.0) / 2.0) / step as f32;
        let [left, bottom] = self.first;
        let (right, top) = (
            left + self.width as i32 - 1,
            bottom + self.height as i32 - 1,
        );
        let min = Vec2::new(from_origin(left), from_origin(bottom));
        let max = Vec2::new(from_origin(right), from_origin(top));
        Self::around(min, max, self.origin, self.spacing * step as f32)
    }

    pub fn count(&self) -> usize {
        self.width * self.height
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
    /// The points for bounced light. Each stands for `step` by `step` others.
    pub coarse: Grid,
    pub step: usize,
}

impl Sheet {
    pub fn new(piece: Piece, face: &Face, spacing: f32, visibility: &Visibility) -> Self {
        let frame = Frame::new(face.plane.normal);
        let step = ((BOUNCE_SPACING / spacing) - 0.01).ceil().max(1.0) as usize;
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
            coarse: grid.coarser(step),
            grid,
            step,
            distance: face.plane.distance,
            piece,
            frame,
        }
    }

    /// Where a position on the face falls, counted in points of `grid`.
    pub fn locate(&self, p: Vec3) -> Vec2 {
        let place = self.frame.flat(p) - self.grid.origin;
        place / self.grid.spacing - Vec2::from(self.grid.first.map(|n| n as f32))
    }

    /// A place on the face, counted in points of `grid` from the origin.
    pub fn position(&self, at: Vec2) -> Vec3 {
        let at = at * self.grid.spacing + self.grid.origin;
        let Frame { right, up, normal } = self.frame;
        normal * self.distance + right * at.x + up * at.y
    }

    /// Of a point of the coarse grid, in the same units.
    pub fn coarse_place(&self, x: usize, y: usize) -> Vec2 {
        let [left, bottom] = self.coarse.first;
        let index = Vec2::new((left + x as i32) as f32, (bottom + y as i32) as f32);
        index * self.step as f32 + (self.step as f32 - 1.0) / 2.0
    }

    /// Where a position on the face falls, counted in points of `coarse`.
    pub fn coarse_position(&self, p: Vec3) -> Vec2 {
        self.in_coarse(self.locate(p))
    }

    /// The same for a place that is counted in points of `grid`.
    fn in_coarse(&self, at: Vec2) -> Vec2 {
        let step = self.step as f32;
        let from_origin = at + Vec2::from(self.grid.first.map(|n| n as f32));
        let coarse = (from_origin - (step - 1.0) / 2.0) / step;
        coarse - Vec2::from(self.coarse.first.map(|n| n as f32))
    }

    /// The light of the coarse grid at a point of the fine one.
    pub fn blend(&self, lights: &[Vec3], point: usize) -> Vec3 {
        let (x, y) = (point % self.grid.width, point / self.grid.width);
        let at = self.in_coarse(Vec2::new(x as f32, y as f32));
        let Grid { width, height, .. } = self.coarse;
        let at = at.clamp(
            Vec2::ZERO,
            Vec2::new((width - 1) as f32, (height - 1) as f32),
        );
        let (left, bottom) = (at.x as usize, at.y as usize);
        let (right, top) = ((left + 1).min(width - 1), (bottom + 1).min(height - 1));
        let part = at - at.floor();
        let row = |y: usize| {
            let start = y * width;
            lights[start + left].lerp(lights[start + right], part.x)
        };
        row(bottom).lerp(row(top), part.y)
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

    /// How far a place on the plane is outside of the piece. Negative inside.
    pub fn outside(&self, place: Vec3) -> f32 {
        let edges = self.edges.iter();
        let outside = edges.map(|(inward, distance)| distance - inward.dot(place));
        outside.fold(f32::MIN, f32::max)
    }

    /// Where to calculate the light that counts for a place on the plane. That is
    /// just above it, if the surface goes on there without anything in between,
    /// or else at the nearest edge of the piece. `None` if a shape covers it.
    pub fn spot(&self, solid: &Rays, place: Vec3, work: &mut u64) -> Option<Vec3> {
        let lift = self.frame.normal * LIFT;
        let near = self.pull_inside(place);
        if near != place
            && self.piece.mover.is_none()
            && solid.has(place - lift, work)
            && !solid.is_blocked(near + lift, place + lift, work)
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
            })
            .map(|piece| Sheet::new(piece, &faces[index], 30.0, &visibility))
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
