// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds which areas a straight line can connect. Such a line goes through a
//! chain of openings, so this follows all chains, and cuts away the parts of each
//! opening that no line through the earlier ones can reach.
//!
//! Quake's `vis` works the same way. "Computing Potentially Visible Sets for
//! Convex Polyhedra" and Seth Teller's thesis from 1992 describe the ideas.

use crate::areas::Areas;
use crate::polygon::{Plane, Polygon};
use crate::split::Opening;
use glam::DVec3;

/// With more, every area sees every other.
const MAX_OPENINGS: usize = 8192;
/// Steps through openings, for the whole map. That is about four seconds. An
/// opening that needs more than its share sees everything that lies beyond it.
const MAX_STEPS: usize = 2_000_000;
/// Openings in one chain.
const MAX_LENGTH: usize = 64;
/// Larger than what rounding does.
const TINY: f64 = 1e-6;
/// How much larger the visible part of an opening is taken, for the same reason:
/// a plane through points close together is less exact far away.
const MARGIN: f64 = 1e-3;

/// For each area, those that can be seen from anywhere in it. It takes less care
/// with areas where no player can be, which `reached` tells.
pub fn visible(openings: &[Opening], reached: &[bool]) -> Vec<Areas> {
    let areas = reached.len();
    if openings.len() > MAX_OPENINGS {
        return vec![(0..areas).collect(); areas];
    }
    let mut out = vec![Vec::new(); areas];
    for (i, opening) in openings.iter().enumerate() {
        out[opening.from].push(i);
    }
    let mut flow = Flow {
        openings,
        out,
        beyond: Vec::new(),
        steps: 0,
    };
    flow.beyond = (0..openings.len()).map(|i| flow.roughly(i)).collect();

    // Those that see little come first, and shorten the work for the others.
    let mut order: Vec<usize> = (0..openings.len()).collect();
    order.retain(|&i| reached[openings[i].from]);
    order.sort_by_key(|&i| flow.beyond[i].count());
    let mut left = MAX_STEPS;
    for (done, &i) in order.iter().enumerate() {
        flow.steps = left / (order.len() - done);
        left -= flow.steps;
        let opening = &openings[i];
        let mut seen = Areas::from_iter([opening.to]);
        let chain = Chain {
            source: opening.polygon,
            source_plane: opening.plane,
            last: None,
            might: flow.beyond[i],
            length: 0,
        };
        let mut passed = Areas::from_iter([opening.from]);
        if flow.follow(&chain, opening.to, &mut passed, &mut seen) {
            flow.beyond[i] = seen;
        }
        left += flow.steps;
    }
    let from = |area: usize| {
        let visible = Areas::from_iter([area]);
        let beyond = flow.out[area].iter().map(|&i| &flow.beyond[i]);
        beyond.fold(visible, |visible, more| visible.or(more))
    };
    let visible: Vec<Areas> = (0..areas).map(from).collect();
    // A line works in both directions, so either is enough to rule it out.
    let both = |from: usize| {
        let seen = (0..areas).filter(|&to| visible[from].has(to) && visible[to].has(from));
        seen.collect()
    };
    (0..areas).map(both).collect()
}

struct Flow<'a> {
    openings: &'a [Opening],
    /// The openings that lead out of each area.
    out: Vec<Vec<usize>>,
    /// For each opening, the areas that a line through it can reach, or more.
    beyond: Vec<Areas>,
    /// How many more are allowed.
    steps: usize,
}

struct Chain {
    /// The part of the first opening that lines through the whole chain can use.
    source: Polygon,
    source_plane: Plane,
    /// The same of the last one, if it is not also the first.
    last: Option<Polygon>,
    /// Areas that can still be reached.
    might: Areas,
    length: usize,
}

impl Flow<'_> {
    /// Everything beyond the plane of an opening.
    fn roughly(&self, first: usize) -> Areas {
        let first = &self.openings[first];
        let mut areas = Areas::from_iter([first.to]);
        let mut waiting = vec![first.to];
        while let Some(area) = waiting.pop() {
            for &next in &self.out[area] {
                let next = &self.openings[next];
                if leads_on(first, next) && !areas.has(next.to) {
                    areas.add(next.to);
                    waiting.push(next.to);
                }
            }
        }
        areas
    }

    /// Adds everything that lines through the chain can reach from `area` on.
    /// Returns false if that takes too long.
    fn follow(&mut self, chain: &Chain, area: usize, passed: &mut Areas, seen: &mut Areas) -> bool {
        if chain.length == MAX_LENGTH {
            return false;
        }
        // A line crosses each area only once, because they are convex.
        let before = *passed;
        passed.add(area);
        for i in 0..self.out[area].len() {
            let index = self.out[area][i];
            let next = &self.openings[index];
            let might = chain.might.and(&self.beyond[index]);
            if passed.has(next.to) || !might.has_more_than(seen) {
                continue;
            }
            if self.steps == 0 {
                return false;
            }
            self.steps -= 1;
            let polygon = next.polygon.in_front(&chain.source_plane.back_by(MARGIN));
            let source = chain.source.in_front(&next.plane.flipped().back_by(MARGIN));
            let (Some(mut polygon), Some(mut source)) = (polygon, source) else {
                continue;
            };
            if let Some(last) = &chain.last {
                let Some(part) = reachable(&source, last, polygon) else {
                    continue;
                };
                polygon = part;
                let Some(part) = reachable(&polygon, last, source) else {
                    continue;
                };
                source = part;
            }
            seen.add(next.to);
            let longer = Chain {
                source,
                source_plane: chain.source_plane,
                last: Some(polygon),
                might,
                length: chain.length + 1,
            };
            if !self.follow(&longer, next.to, passed, seen) {
                return false;
            }
        }
        *passed = before;
        true
    }
}

/// Whether a line through the first opening can go on through the second one.
fn leads_on(first: &Opening, next: &Opening) -> bool {
    // On the same plane it can only be one that leads the same way. Then there is
    // almost nothing between them.
    let same_way = first.plane.normal.dot(next.plane.normal) > 0.0;
    let least = if same_way { -TINY } else { TINY };
    first.plane.heights(next.polygon.corners()).1 > least
        && next.plane.heights(first.polygon.corners()).0 < -least
}

/// The part of `target` that straight lines from `source` through `middle` can
/// reach. A plane with all of `source` behind it and all of `middle` in front
/// keeps those lines in front from there on.
fn reachable(source: &Polygon, middle: &Polygon, target: Polygon) -> Option<Polygon> {
    let mut target = target;
    for (edges, points, is_source) in [(source, middle, true), (middle, source, false)] {
        let next = edges.corners().iter().cycle().skip(1);
        for (&a, &b) in edges.corners().iter().zip(next) {
            for &c in points.corners() {
                let normal = (b - a).cross(c - a);
                let length = normal.length();
                // Too close together to be exact.
                if length < 1e-4 {
                    continue;
                }
                let mut plane = Plane {
                    normal: normal / length,
                    distance: (normal / length).dot(a),
                };
                // The point is on the plane, so the others decide the side.
                let (low, high) = plane.heights(points.corners());
                if low < -TINY && high > TINY {
                    continue;
                }
                if (high > TINY) != is_source {
                    plane = plane.flipped();
                }
                if separates(&plane, source.corners(), middle.corners()) {
                    target = target.in_front(&plane.back_by(MARGIN))?;
                }
            }
        }
    }
    Some(target)
}

fn separates(plane: &Plane, behind: &[DVec3], front: &[DVec3]) -> bool {
    let (behind, front) = (plane.heights(behind), plane.heights(front));
    behind.1 <= TINY && front.0 >= -TINY && (behind.0 < -TINY || front.1 > TINY)
}
