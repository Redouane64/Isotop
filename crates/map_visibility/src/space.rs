// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where players can get to, on a grid of points. It finds holes to the outside,
//! and tells rooms from the unused space between them. That only guides the
//! choice of areas: nothing depends on it being exact.

use crate::drawn;
use crate::polygon::Plane;
use glam::DVec3;
use map_api::{Brush, Map};
use std::collections::VecDeque;

/// Distance between points, in metres. Larger maps get wider ones.
const SPACING: f64 = 0.25;
const MAX_POINTS: usize = 4_000_000;
/// How many lines may be compared with a shape. Less than two seconds of work.
const MAX_LINES: usize = 10_000_000;
/// Shapes that are closer together than twice this leave no gap.
const GROW: f64 = 1e-3;
/// Of the start above a spawn: the middle of a player.
const MIDDLE: f64 = 0.9;

/// For each point: the lowest three bits say whether the way to the next point
/// along x, y and z is blocked.
const FROM: u8 = 1 << 3;
/// Above those, 0 for a point that was not reached, 1 to 6 for the direction it
/// was reached in, and 7 for a start.
const START: u8 = 7;

pub struct Space {
    origin: DVec3,
    spacing: f64,
    size: [usize; 3],
    points: Vec<u8>,
    /// The first point outside the map that was reached.
    outside: Option<usize>,
}

impl Space {
    /// Where players can get to from the spawns. `None` if that would take too long.
    pub fn new(map: &Map) -> Option<Self> {
        Self::around(map, &starts(map))
    }

    /// What can be reached from other places.
    pub fn around(map: &Map, starts: &[DVec3]) -> Option<Self> {
        let bounds = drawn(map).map(Brush::bounds);
        let (min, max) = bounds.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        let (min, extent) = (min.as_dvec3(), (max - min).as_dvec3());
        // The first and the last points on each axis lie outside of the map.
        let sizes = |spacing: f64| (extent / spacing).ceil().to_array().map(|n| n as usize + 3);
        let mut spacing = SPACING;
        while sizes(spacing).iter().product::<usize>() > MAX_POINTS {
            spacing *= 1.1;
        }
        let size = sizes(spacing);
        let mut space = Self {
            origin: min - 0.73 * spacing,
            spacing,
            size,
            points: vec![0; size.iter().product()],
            outside: None,
        };
        let mut lines = 0;
        for brush in drawn(map) {
            for axis in 0..3 {
                lines += space.block(brush, axis);
                if lines > MAX_LINES {
                    return None;
                }
            }
        }
        space.fill(map, starts);
        Some(space)
    }

    fn index(&self, at: [usize; 3]) -> usize {
        (at[2] * self.size[1] + at[1]) * self.size[0] + at[0]
    }

    fn coordinates(&self, index: usize) -> [usize; 3] {
        let [x, y, _] = self.size;
        [index % x, index / x % y, index / x / y]
    }

    fn position(&self, index: usize) -> DVec3 {
        let at = self.coordinates(index).map(|n| n as f64);
        self.origin + DVec3::from(at) * self.spacing
    }

    /// The points inside a range of one coordinate.
    fn range(&self, axis: usize, low: f64, high: f64) -> std::ops::Range<usize> {
        let count = |p: f64| ((p - self.origin[axis]) / self.spacing).ceil().max(0.0) as usize;
        count(low)..count(high).min(self.size[axis])
    }

    /// Blocks the ways along one axis that lead through a brush, and returns how
    /// many lines it looked at.
    fn block(&mut self, brush: &Brush, axis: usize) -> usize {
        let planes: Vec<Plane> = brush.faces().iter().map(|f| plane(&f.plane)).collect();
        let (min, max) = brush.bounds();
        let (min, max) = (min.as_dvec3() - GROW, max.as_dvec3() + GROW);
        let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
        let (across, up) = (self.range(b, min[b], max[b]), self.range(c, min[c], max[c]));
        for (i, j) in up.clone().flat_map(|j| across.clone().map(move |i| (i, j))) {
            let mut at = [0; 3];
            (at[b], at[c]) = (i, j);
            let start = self.position(self.index(at));
            let (mut enter, mut leave) = (0.0, self.size[axis] as f64);
            for plane in &planes {
                let height = plane.height(start) - GROW;
                let slope = plane.normal[axis] * self.spacing;
                if slope.abs() < 1e-9 {
                    if height > 0.0 {
                        leave = -1.0;
                    }
                } else if slope > 0.0 {
                    leave = f64::min(leave, -height / slope);
                } else {
                    enter = f64::max(enter, -height / slope);
                }
            }
            if enter > leave {
                continue;
            }
            let first = (enter.ceil() as usize).saturating_sub(1);
            for step in first..=(leave as usize).min(self.size[axis] - 1) {
                at[axis] = step;
                let index = self.index(at);
                self.points[index] |= 1 << axis;
            }
        }
        across.len() * up.len()
    }

    /// The point one step along an axis, if there is a free way to it.
    fn step(&self, index: usize, axis: usize, forward: bool) -> Option<usize> {
        let stride = [1, self.size[0], self.size[0] * self.size[1]][axis];
        let at = self.coordinates(index)[axis];
        let (next, way) = match forward {
            true if at + 1 < self.size[axis] => (index + stride, index),
            false if at > 0 => (index - stride, index - stride),
            _ => return None,
        };
        (self.points[way] & 1 << axis == 0).then_some(next)
    }

    /// The eight points around a place. `None` if it is outside of the grid.
    fn around_place(&self, place: DVec3) -> Option<[usize; 8]> {
        let low = ((place - self.origin) / self.spacing).floor();
        let is_near = |axis: usize| (0.0..self.size[axis] as f64 - 1.0).contains(&low[axis]);
        if !(0..3).all(is_near) {
            return None;
        }
        let low = low.to_array().map(|n| n as usize);
        let corner = |i: usize| [0, 1, 2].map(|axis| low[axis] + (i >> axis & 1));
        Some(std::array::from_fn(|i| self.index(corner(i))))
    }

    pub fn is_in_grid(&self, place: DVec3) -> bool {
        self.around_place(place).is_some()
    }

    /// Whether all points around a place were reached.
    pub fn surrounds(&self, place: DVec3) -> bool {
        let around = self.around_place(place);
        around.is_some_and(|around| around.iter().all(|&i| self.points[i] >= FROM))
    }

    /// Goes everywhere that a point can get from the starts.
    fn fill(&mut self, map: &Map, starts: &[DVec3]) {
        let mut waiting = VecDeque::new();
        for &start in starts {
            let Some(around) = self.around_place(start) else {
                continue;
            };
            for index in around {
                let to = self.position(index);
                let mut brushes = drawn(map);
                if self.points[index] < FROM && !brushes.any(|b| is_between(b, start, to)) {
                    self.points[index] |= START * FROM;
                    waiting.push_back(index as u32);
                }
            }
        }
        while let Some(index) = waiting.pop_front() {
            let index = index as usize;
            for way in 0..6_usize {
                let (axis, forward) = (way / 2, way.is_multiple_of(2));
                let Some(next) = self.step(index, axis, forward) else {
                    if self.outside.is_none() && self.is_edge(index, axis, forward) {
                        self.outside = Some(index);
                    }
                    continue;
                };
                if self.points[next] < FROM {
                    self.points[next] |= (way as u8 + 1) * FROM;
                    waiting.push_back(next as u32);
                }
            }
        }
    }

    fn is_edge(&self, index: usize, axis: usize, forward: bool) -> bool {
        let last = if forward { self.size[axis] - 1 } else { 0 };
        self.coordinates(index)[axis] == last
    }

    pub fn spacing(&self) -> f64 {
        self.spacing
    }

    /// Whether the map is open to the outside from the starts.
    pub fn reached_outside(&self) -> bool {
        self.outside.is_some()
    }

    /// Whether players can get close to here.
    pub fn is_reached(&self, p: DVec3) -> bool {
        let at = ((p - self.origin) / self.spacing).round().to_array();
        let inside = |axis: usize| (0.0..self.size[axis] as f64).contains(&at[axis]);
        (0..3).all(inside) && self.points[self.index(at.map(|n| n as usize))] >= FROM
    }

    /// Whether any point in a box that `is_in` holds for was reached. `None` if there are no
    /// such points.
    pub fn has_reached(
        &self,
        min: DVec3,
        max: DVec3,
        is_in: impl Fn(DVec3) -> bool,
    ) -> Option<bool> {
        let [across, along, up] = [0, 1, 2].map(|axis| self.range(axis, min[axis], max[axis]));
        let mut found = None;
        for (z, y) in up.flat_map(|z| along.clone().map(move |y| (z, y))) {
            for x in across.clone() {
                let index = self.index([x, y, z]);
                if is_in(self.position(index)) {
                    if self.points[index] >= FROM {
                        return Some(true);
                    }
                    found = Some(false);
                }
            }
        }
        found
    }

    /// One bit for each point.
    pub fn reached_bits(&self) -> Vec<u8> {
        let byte = |points: &[u8]| points.iter().fold(0, |b, &p| b << 1 | u8::from(p >= FROM));
        self.points.chunks(8).map(byte).collect()
    }

    /// Some of the points that were reached, evenly chosen.
    pub fn reached(&self, about: usize) -> Vec<DVec3> {
        self.some(about, |index| self.points[index] >= FROM)
    }

    /// Some of the points that are neither reached nor in a shape, evenly chosen.
    pub fn unused(&self, about: usize) -> Vec<DVec3> {
        self.some(about, |index| {
            let is_free = |way: usize| self.step(index, way / 2, way.is_multiple_of(2)).is_some();
            self.points[index] < FROM && (0..6).any(is_free)
        })
    }

    fn some(&self, about: usize, wanted: impl Fn(usize) -> bool) -> Vec<DVec3> {
        let all = || (0..self.points.len()).filter(|&index| wanted(index));
        let every = all().count().div_ceil(about).max(1);
        all().step_by(every).map(|i| self.position(i)).collect()
    }

    /// The last place that is still surrounded, on the shortest way from a spawn
    /// to the outside, if there is one.
    pub fn leak(&self) -> Option<DVec3> {
        let mut path = vec![self.outside?];
        loop {
            let last = path[path.len() - 1];
            let from = self.points[last] / FROM;
            if from == START {
                break;
            }
            let way = usize::from(from - 1);
            // Back against the direction it came in.
            let back = self.step(last, way / 2, way % 2 != 0);
            path.push(back.expect("the way was free"));
        }
        let walls = |index: usize| (0..6).filter(|way| self.has_wall(index, *way)).count();
        // In a hole, five sides are closed. Without a ceiling and one wall, it is
        // four from the start.
        let least = path.iter().map(|&index| walls(index)).max()?.min(5);
        let place = path.into_iter().find(|&index| walls(index) >= least)?;
        (least >= 4).then(|| self.position(place))
    }

    /// Whether anything is in this direction, however far away.
    fn has_wall(&self, mut index: usize, way: usize) -> bool {
        let (axis, forward) = (way / 2, way.is_multiple_of(2));
        while let Some(next) = self.step(index, axis, forward) {
            index = next;
        }
        !self.is_edge(index, axis, forward)
    }
}

/// The middle of a player at each spawn.
pub fn starts(map: &Map) -> Vec<DVec3> {
    let spawns = map.spawns.iter();
    spawns
        .map(|spawn| spawn.position.as_dvec3() + DVec3::Z * MIDDLE)
        .collect()
}

/// Whether a brush is on the straight way between two points.
fn is_between(brush: &Brush, from: DVec3, to: DVec3) -> bool {
    let (mut enter, mut leave) = (0.0, 1.0);
    for face in brush.faces() {
        let plane = plane(&face.plane);
        let (a, b) = (plane.height(from) - GROW, plane.height(to) - GROW);
        if a > 0.0 && b > 0.0 {
            return false;
        }
        if a > 0.0 {
            enter = f64::max(enter, a / (a - b));
        } else if b > 0.0 {
            leave = f64::min(leave, a / (a - b));
        }
    }
    enter <= leave
}

/// The same plane, with a normal that is exactly 1 long.
pub fn plane(plane: &map_api::Plane) -> Plane {
    let normal = plane.normal.as_dvec3();
    let length = normal.length();
    Plane {
        normal: normal / length,
        distance: f64::from(plane.distance) / length,
    }
}
