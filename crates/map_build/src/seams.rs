// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes sheets agree where they meet and look like one surface: pieces of one
//! wall, walls of two shapes in one plane, and the sides of a curve.
//!
//! Their light is calculated separately, and close to a corner or on a curve it
//! can differ. Each sheet then changes as little as possible, so that both have
//! the same light along the edge.

use crate::sheets::{Coarse, Grid, Sheet};
use crate::solve::Lights;
use glam::{IVec3, Vec2, Vec3};
use std::collections::HashMap;

/// How far apart, in metres, the edges of two sheets can be.
const APART: f32 = 2e-3;
/// Shorter ones, in metres, are only corners that touch.
const SHORT: f32 = 0.02;
/// Sheets seem to be one surface if they face the same way, up to this cosine.
const SAME_WAY: f32 = 0.999;
/// The other sheets at one edge. More can only be copies in the same place.
const MAX_OTHERS: usize = 64;
/// How often all places are corrected, for at most this many corrections. Each of
/// them disturbs those next to it a little.
const MAX_ROUNDS: usize = 256;
const MAX_CORRECTIONS: usize = 64_000_000;
/// Pairs of places after which the remaining seams stay as they are. They take
/// 64 MB. The largest example needs 260,000.
const MAX_PLACES: usize = 2_000_000;
/// Less than anyone can see.
const ENOUGH: f32 = 2e-3;

/// A line that two sheets share.
pub struct Seam {
    sheets: [usize; 2],
    from: Vec3,
    to: Vec3,
}

/// Every edge of the sheets, by place.
pub struct Edges<'a> {
    sheets: &'a [Sheet],
    cell: f32,
    cells: HashMap<IVec3, Vec<(usize, Vec3, Vec3)>>,
}

impl<'a> Edges<'a> {
    /// `spacing` is that of most points.
    pub fn new(sheets: &'a [Sheet], spacing: f32) -> Self {
        let mut edges = Self {
            sheets,
            cell: 8.0 * spacing,
            cells: HashMap::new(),
        };
        for (i, sheet) in sheets.iter().enumerate() {
            for (from, to) in sheet.sides() {
                for cell in edges.cells(from, to) {
                    edges.cells.entry(cell).or_default().push((i, from, to));
                }
            }
        }
        edges
    }

    /// Every cell that a line passes, and some next to it.
    fn cells(&self, from: Vec3, to: Vec3) -> Vec<IVec3> {
        let parts = (from.distance(to) / self.cell).ceil().max(1.0);
        let mut cells = Vec::new();
        for i in 0..parts as usize {
            let [a, b] = [i, i + 1].map(|i| from.lerp(to, i as f32 / parts));
            let cell = |place: Vec3| (place / self.cell).floor().as_ivec3();
            let (min, max) = (cell(a.min(b) - APART), cell(a.max(b) + APART));
            for x in min.x..=max.x {
                for y in min.y..=max.y {
                    cells.extend((min.z..=max.z).map(|z| IVec3::new(x, y, z)));
                }
            }
        }
        cells.sort_unstable_by_key(|cell| cell.to_array());
        cells.dedup();
        cells
    }

    /// Where a sheet meets those that come after it.
    pub fn seams(&self, index: usize, work: &mut u64) -> Vec<Seam> {
        let sheet = &self.sheets[index];
        let mut seams = Vec::new();
        for (a, b) in sheet.sides() {
            let length = a.distance(b);
            let along = (b - a) / length;
            let mut found: Vec<Seam> = Vec::new();
            for cell in self.cells(a, b) {
                let near = self.cells.get(&cell).map_or(&[][..], |edges| edges);
                *work += near.len() as u64 / 4;
                for &(other, c, d) in near {
                    let is_new = other > index && found.iter().all(|s| s.sheets[1] != other);
                    // The other one lies on the other side, so its edge goes back.
                    let (start, end) = (along.dot(d - a).max(0.0), along.dot(c - a).min(length));
                    if !is_new || end - start < SHORT || found.len() >= MAX_OTHERS {
                        continue;
                    }
                    let is_on_line = |p: Vec3| (a + along * along.dot(p - a)).distance(p) < APART;
                    let [from, to] = [start, end].map(|place| a + along * place);
                    let other_sheet = &self.sheets[other];
                    let is_one_surface =
                        |p: Vec3| sheet.facing(p).dot(other_sheet.facing(p)) > SAME_WAY;
                    if is_on_line(c)
                        && is_on_line(d)
                        && other_sheet.piece.mover == sheet.piece.mover
                        // Light ends there while the door is closed.
                        && other_sheet.piece.under == sheet.piece.under
                        && is_one_surface(from)
                        && is_one_surface(to)
                    {
                        found.push(Seam {
                            sheets: [index, other],
                            from,
                            to,
                        });
                    }
                }
            }
            seams.extend(found);
        }
        seams
    }
}

/// A place between four points of a sheet. There are many, so it is small.
struct Place {
    sheet: u32,
    /// The first of the points.
    start: u32,
    /// How far it is from there to the next points.
    part: Vec2,
}

impl Place {
    /// `at` is counted in points of the grid.
    fn new(sheet: usize, grid: &Grid, at: Vec2) -> Self {
        let last = Vec2::new((grid.width - 1) as f32, (grid.height - 1) as f32);
        let at = at.clamp(Vec2::ZERO, last);
        // Every grid has at least two points in each direction.
        let first = at.floor().min(last - 1.0);
        let (part, start) = (at - first, first.y as usize * grid.width + first.x as usize);
        Self {
            sheet: sheet as u32,
            start: start as u32,
            part,
        }
    }

    /// The four points in a grid of this width.
    fn points(&self, width: usize) -> [usize; 4] {
        let start = self.start as usize;
        [start, start + 1, start + width, start + width + 1]
    }

    /// How much each of them counts.
    fn shares(&self) -> [f32; 4] {
        let (part, rest) = (self.part, 1.0 - self.part);
        [
            rest.x * rest.y,
            part.x * rest.y,
            rest.x * part.y,
            part.x * part.y,
        ]
    }

    fn light(&self, lights: &[Option<Lights>], widths: &[usize]) -> Vec3 {
        let sheet = self.sheet as usize;
        let Some(lights) = &lights[sheet] else {
            return Vec3::ZERO;
        };
        let points = self.points(widths[sheet]).into_iter().zip(self.shares());
        points.map(|(i, share)| lights[i] * share).sum()
    }

    fn add(&self, lights: &mut [Option<Lights>], widths: &[usize], light: Vec3) {
        let sheet = self.sheet as usize;
        if let Some(lights) = &mut lights[sheet] {
            for (i, share) in self.points(widths[sheet]).into_iter().zip(self.shares()) {
                lights[i] += light * share;
            }
        }
    }
}

/// Changes lights until they agree along the seams. They are at these `points`
/// of a sheet.
pub fn close(
    seams: &[Seam],
    sheets: &[Sheet],
    lights: &mut [Option<Lights>],
    points: impl Fn(&Sheet) -> Coarse,
) {
    let widths: Vec<usize> = sheets.iter().map(|s| points(s).grid.width).collect();
    let steps = |seam: &Seam| {
        let spacing = (seam.sheets).map(|i| points(&sheets[i]).grid.spacing.max_element());
        // Between two points, light on a line is a parabola: three places fix it.
        let steps = seam.from.distance(seam.to) / spacing[0].min(spacing[1]) * 2.0;
        steps.ceil().max(2.0)
    };
    let mut count = 0;
    let is_used = |seam: &&Seam| {
        let is_lit = seam.sheets.iter().all(|&i| lights[i].is_some());
        if is_lit {
            count += steps(seam) as usize + 1;
        }
        is_lit && count <= MAX_PLACES
    };
    let seams: Vec<&Seam> = seams.iter().filter(is_used).collect();
    // A list that grows would need more memory for a moment.
    let mut places: Vec<[Place; 2]> = Vec::with_capacity(count.min(MAX_PLACES));
    for seam in seams {
        let steps = steps(seam);
        for i in 0..=steps as usize {
            let place = seam.from.lerp(seam.to, i as f32 / steps);
            places.push(seam.sheets.map(|sheet| {
                let points = points(&sheets[sheet]);
                let at = points.locate(sheets[sheet].place(place));
                Place::new(sheet, &points.grid, at)
            }));
        }
    }
    let rounds = (MAX_CORRECTIONS / places.len().max(1)).clamp(8, MAX_ROUNDS);
    for _ in 0..rounds {
        let mut worst = 0.0f32;
        for [a, b] in &places {
            let difference = b.light(lights, &widths) - a.light(lights, &widths);
            let most = difference.abs().max_element();
            if most == 0.0 {
                continue; // So that darkness stays exactly dark.
            }
            worst = worst.max(most);
            let squares = a.shares().into_iter().chain(b.shares());
            let squares = squares.map(|share| share * share);
            // The smallest change of the points that makes both the same.
            let change = difference / squares.sum::<f32>();
            a.add(lights, &widths, change);
            b.add(lights, &widths, -change);
        }
        if worst < ENOUGH {
            break;
        }
    }
    for light in lights.iter_mut().flatten().flatten() {
        *light = light.max(Vec3::ZERO);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_take_little_memory() {
        assert!(MAX_PLACES * size_of::<[Place; 2]>() <= 64_000_000);
    }
}
