// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds which zones a straight line can connect. Such a line goes through a
//! chain of openings, so this follows all chains, and cuts away the parts of each
//! opening that no line through the earlier ones can reach.
//!
//! Quake's `vis` works the same way. "Computing Potentially Visible Sets for
//! Convex Polyhedra" and Seth Teller's thesis from 1992 describe the ideas.

use crate::areas::Areas;
use crate::leaves::Zone;
use crate::polygon::{Plane, Polygon};
use glam::DVec3;
use std::collections::HashMap;

/// What lies open between two zones, for each direction once.
pub struct Opening {
    pub from: usize,
    pub to: usize,
    pub polygon: Polygon,
    /// Its front is on the side of `to`.
    pub plane: Plane,
}

/// With more, every zone sees every other.
const MAX_OPENINGS: usize = 8192;
/// Steps through openings, for the whole map. That is about four seconds. An
/// opening that needs more than its share sees everything that lies beyond it.
const MAX_STEPS: usize = 2_000_000;
/// The same for what eyes see, in addition.
const MAX_EYE_STEPS: usize = 2_000_000;
/// And from the small boxes.
const MAX_BOX_STEPS: usize = 3_000_000;
/// Openings in one chain.
const MAX_LENGTH: usize = 64;
/// Larger than what rounding does.
const TINY: f64 = 1e-6;
/// How much larger the visible part of an opening is taken, for the same reason:
/// a plane through points close together is less exact far away.
const MARGIN: f64 = 1e-3;

/// What can be seen: from anywhere in each zone, and from where eyes are.
pub struct Seen {
    /// One that sees another is also seen by it.
    pub from_all: Vec<Areas>,
    /// From each of the boxes.
    pub from_boxes: Vec<Areas>,
}

/// The lowest and the highest corner.
type Box = (DVec3, DVec3);

/// `boxes` are smaller parts of zones with eyes. Zones in groups without eyes are not worth
/// the work, so all of a group sees each other.
pub fn visible(openings: &[Opening], zones: &[Zone], boxes: &[(usize, Box)]) -> Seen {
    let count = zones.len();
    let has_eyes = |zone: &Zone| zone.eyes.is_some();
    let group = |zone: usize| -> Areas {
        let same = (0..count).filter(|&other| zones[other].group == zones[zone].group);
        same.collect()
    };
    if openings.len() > MAX_OPENINGS {
        let from_all: Vec<Areas> = (0..count).map(group).collect();
        return Seen {
            from_boxes: boxes.iter().map(|(zone, _)| from_all[*zone]).collect(),
            from_all,
        };
    }
    let mut out = vec![Vec::new(); count];
    for (i, opening) in openings.iter().enumerate() {
        out[opening.from].push(i);
    }
    let mut flow = Flow {
        openings,
        out,
        beyond: Vec::new(),
        steps: 0,
        limits: Vec::new(),
    };
    flow.beyond = (0..openings.len()).map(|i| flow.roughly(i)).collect();

    // Those that see little come first, and shorten the work for the others.
    let mut order: Vec<usize> = (0..openings.len()).collect();
    order.retain(|&i| has_eyes(&zones[openings[i].from]));
    order.sort_by_key(|&i| flow.beyond[i].count());
    let mut left = MAX_STEPS;
    for (done, &i) in order.iter().enumerate() {
        flow.steps = left / (order.len() - done);
        left -= flow.steps;
        if let Some(seen) = flow.through(i, flow.beyond[i]) {
            flow.beyond[i] = seen;
        }
        left += flow.steps;
    }
    let mut groups = HashMap::new();
    let from = |zone: usize| {
        if zones
            .iter()
            .any(|z| z.group == zones[zone].group && has_eyes(z))
        {
            let visible = Areas::from_iter([zone]);
            let beyond = flow.out[zone].iter().map(|&i| &flow.beyond[i]);
            return beyond.fold(visible, |visible, more| visible.or(more));
        }
        *groups
            .entry(zones[zone].group)
            .or_insert_with(|| group(zone))
    };
    let visible: Vec<Areas> = (0..count).map(from).collect();
    // A line works in both directions, so either is enough to rule it out.
    let both = |from: usize| {
        let seen = (0..count).filter(|&to| visible[from].has(to) && visible[to].has(from));
        seen.collect()
    };
    let from_all: Vec<Areas> = (0..count).map(both).collect();

    // First from the whole zone, and then from each box only what that allows.
    let mut from_eyes = from_all.clone();
    let pad = f64::from(crate::NEAR) * 2.0;
    let whole = zones.iter().enumerate().filter_map(|(zone, kind)| {
        let (min, max) = kind.eyes?;
        Some((zone, (min - pad, max + pad)))
    });
    let whole: Vec<(usize, Box)> = whole.collect();
    let seen = flow.look_from(&whole, &from_all, MAX_EYE_STEPS);
    for ((zone, _), seen) in whole.iter().zip(seen) {
        from_eyes[*zone] = seen;
    }
    let from_boxes = flow.look_from(boxes, &from_eyes, MAX_BOX_STEPS);
    Seen {
        from_all,
        from_boxes,
    }
}

/// Planes that all lines from a box through an opening are in front of, once they are
/// through.
fn limits(eyes: Box, opening: &Polygon) -> Vec<Plane> {
    let corner = |i: usize| {
        let pick = |axis: usize| if i >> axis & 1 == 0 { eyes.0 } else { eyes.1 };
        DVec3::new(pick(0).x, pick(1).y, pick(2).z)
    };
    let corners: [DVec3; 8] = std::array::from_fn(corner);
    let of_box = (0..8).flat_map(|i| {
        let others = [1, 2, 4].into_iter().filter(move |bit| i & bit == 0);
        others.map(move |bit| (corners[i], corners[i | bit]))
    });
    let of_box: Vec<_> = of_box.collect();
    let next = opening.corners().iter().cycle().skip(1);
    let of_opening = opening.corners().iter().copied().zip(next.copied());
    let of_opening: Vec<_> = of_opening.collect();
    let mut planes: Vec<Plane> = Vec::new();
    for (edges, points) in [(of_box, opening.corners()), (of_opening, &corners[..])] {
        for (&(a, b), &c) in edges
            .iter()
            .flat_map(|e| points.iter().map(move |c| (e, c)))
        {
            let Some(plane) = plane_through(a, b, c) else {
                continue;
            };
            for plane in [plane, plane.flipped()] {
                let is_known = |other: &Plane| other.normal.distance(plane.normal) < 1e-6;
                if separates(&plane, &corners, opening.corners()) && !planes.iter().any(is_known) {
                    planes.push(plane.back_by(MARGIN));
                }
            }
        }
    }
    planes
}

/// `None` if the places are too close together to be exact.
fn plane_through(a: DVec3, b: DVec3, c: DVec3) -> Option<Plane> {
    let normal = (b - a).cross(c - a);
    let length = normal.length();
    (length >= 1e-4).then(|| Plane {
        normal: normal / length,
        distance: (normal / length).dot(a),
    })
}

struct Flow<'a> {
    openings: &'a [Opening],
    /// The openings that lead out of each area.
    out: Vec<Vec<usize>>,
    /// For each opening, the areas that a line through it can reach, or more.
    beyond: Vec<Areas>,
    /// How many more are allowed.
    steps: usize,
    /// Only what is in front of all these counts.
    limits: Vec<Plane>,
}

struct Chain {
    /// The openings that it begins and ends with.
    ends: [usize; 2],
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

    /// What can be seen from boxes in zones, of what `might` says for each zone.
    fn look_from(&mut self, boxes: &[(usize, Box)], might: &[Areas], steps: usize) -> Vec<Areas> {
        let mut left = steps;
        let see = |(done, (zone, eyes)): (usize, &(usize, Box))| {
            let mut seen = Areas::from_iter([*zone]);
            let share = left / (boxes.len() - done);
            self.steps = share;
            for i in self.out[*zone].clone() {
                let might = self.beyond[i].and(&might[*zone]);
                if !might.has_more_than(&seen) {
                    continue;
                }
                self.limits = limits(*eyes, &self.openings[i].polygon);
                let through = self.through(i, might).unwrap_or(might);
                seen = seen.or(&through.and(&might));
            }
            left -= share - self.steps;
            seen
        };
        boxes.iter().enumerate().map(see).collect()
    }

    /// Everything of `might` that lines through an opening can reach. `None` if that takes
    /// too long.
    fn through(&mut self, first: usize, might: Areas) -> Option<Areas> {
        let opening = &self.openings[first];
        let mut seen = Areas::from_iter([opening.to]);
        let chain = Chain {
            ends: [first; 2],
            source: opening.polygon,
            source_plane: opening.plane,
            last: None,
            might,
            length: 0,
        };
        let mut passed = Areas::from_iter([opening.from]);
        let is_done = self.follow(&chain, opening.to, &mut passed, &mut seen);
        is_done.then_some(seen)
    }

    /// Adds everything that lines through the chain can reach from `area` on.
    /// Returns false if that takes too long.
    fn follow(&mut self, chain: &Chain, area: usize, passed: &mut Areas, seen: &mut Areas) -> bool {
        if chain.length == MAX_LENGTH {
            return false;
        }
        // A line can leave a zone and come back, because zones are not always convex. But
        // whatever it reaches then, it also reaches on a shorter chain.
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
            if !(chain.ends.iter()).all(|&end| leads_on(&self.openings[end], next)) {
                continue;
            }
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
            let polygon =
                (self.limits.iter()).try_fold(polygon, |polygon, limit| polygon.in_front(limit));
            let Some(polygon) = polygon else {
                continue;
            };
            seen.add(next.to);
            let longer = Chain {
                ends: [chain.ends[0], index],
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
    // On the same plane, two opposite openings cannot be crossed in sequence.
    let opposite = first.plane.normal.dot(next.plane.normal) < -0.9999;
    let least = if opposite { TINY } else { -TINY };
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
                let Some(mut plane) = plane_through(a, b, c) else {
                    continue;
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
    behind.1 <= 1e-9 && front.0 >= -1e-9 && (behind.0 < -TINY || front.1 > TINY)
}
