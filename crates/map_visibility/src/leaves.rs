// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Cuts the space that the shapes of a map leave free into convex pieces, and
//! finds which of them belong together. Walls separate the rooms of a map from
//! the empty space around them, also where one area holds both.
//!
//! It is exact, up to gaps that are too narrow to count. A shape that it leaves
//! out because there are too many only joins what it would separate.

use crate::drawn;
use crate::flow::Opening;
use crate::polygon::{Plane, Polygon};
use crate::space::{self, Space};
use crate::split;
use crate::{Node, Place};
use glam::DVec3;
use map_api::{Brush, Map};
use std::collections::{BTreeMap, BTreeSet};

/// With more, smaller shapes are left out.
const MAX_LEAVES: usize = 60_000;
/// How often a piece may be compared with a shape, and how often two sides with each
/// other, for the whole map. That is about a second each.
const MAX_WORK: usize = 300_000_000;
/// Shapes that are closer together than twice this leave no gap, in metres.
const GROW: f64 = 1e-3;
/// Anything thinner is not cut. Less than `GROW`, so that shapes that touch still
/// leave no gap.
const THIN: f64 = 2e-5;
/// Two pieces that share less than this are not connected, in square metres.
const NO_AREA: f64 = 1e-7;
/// Lifts a surface off the side of the shape that it belongs to.
pub(crate) const LIFT: f64 = 1.5 * GROW;
/// Less of a surface doesn't count as visible, in square metres.
const NOTHING: f64 = 1e-5;

/// Nobody fits into closed spaces that are smaller than this, in metres.
const ROOM: DVec3 = DVec3::new(0.4, 0.4, 0.8);
/// With points further apart than this, players could get past them, in metres.
const MAX_SPACING: f64 = 0.55;
/// How far an eye can be from the middle of a player, beside them, in metres.
const AROUND: f64 = 0.3;
/// How close to a wall an eye can get, in metres.
const CLEARANCE: f64 = 0.04;
/// The first planes are the outer sides of the map.
const OUTER: usize = 6;

/// A convex piece of free space.
#[derive(Clone)]
struct Leaf {
    min: DVec3,
    max: DVec3,
    sides: Vec<Side>,
    /// Inside of a shape that people can see through.
    is_see_through: bool,
}

#[derive(Clone)]
struct Side {
    /// Index into `Leaves::planes`.
    plane: usize,
    /// Whether the leaf is in front of that plane, and not behind it.
    in_front: bool,
    corners: Vec<DVec3>,
}

pub struct Leaves {
    planes: Vec<Plane>,
    /// Those of each area one after the other.
    all: Vec<Leaf>,
    /// Where those of each area begin in `all`, and where the last ones end.
    starts: Vec<usize>,
    /// The zone that each is in.
    zones: Vec<usize>,
    /// What each zone is.
    pub kinds: Vec<Zone>,
}

/// Leaves of one area that are connected within it.
#[derive(Clone, Debug)]
pub struct Zone {
    pub area: usize,
    /// The box around all places where an eye can be. `None` if it can't be in it.
    pub eyes: Option<(DVec3, DVec3)>,
    /// Zones with the same number may be connected, whatever the way. Those with others
    /// never are.
    pub group: usize,
}

/// Sets of numbers that can be joined.
struct Groups(Vec<usize>);

impl Groups {
    fn new(count: usize) -> Self {
        Self((0..count).collect())
    }

    fn first(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.first(a), self.first(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// Two leaves that share a side, or a part of it.
struct Contact {
    /// Behind the plane and in front of it.
    leaves: [usize; 2],
    plane: usize,
    polygon: Polygon,
}

impl Leaf {
    /// Everything in a box whose sides have these planes: the lowest x, y and z, which it is
    /// in front of, and then the highest, which it is behind.
    fn of_box(min: DVec3, max: DVec3) -> Self {
        let side = |axis: usize, in_front: bool| {
            let corner = |i: usize| {
                let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
                let mut corner = if in_front { min } else { max };
                corner[b] = if i == 1 || i == 2 { max[b] } else { min[b] };
                corner[c] = if i >= 2 { max[c] } else { min[c] };
                corner
            };
            Side {
                plane: axis + if in_front { 0 } else { 3 },
                in_front,
                corners: (0..4).map(corner).collect(),
            }
        };
        let sides = [true, false].into_iter();
        Self {
            min,
            max,
            sides: sides
                .flat_map(|front| (0..3).map(move |axis| side(axis, front)))
                .collect(),
            is_see_through: false,
        }
    }

    fn heights(&self, plane: &Plane) -> (f64, f64) {
        // The box around it often shows enough.
        let (middle, half) = ((self.min + self.max) / 2.0, (self.max - self.min) / 2.0);
        let (height, reach) = (plane.height(middle), plane.normal.abs().dot(half));
        if height.abs() > reach {
            return (height - reach, height + reach);
        }
        let corners = self.sides.iter().flat_map(|side| &side.corners);
        corners.fold((f64::MAX, f64::MIN), |(low, high), &p| {
            let height = plane.height(p);
            (low.min(height), high.max(height))
        })
    }

    /// The parts in front of a plane and behind it. All of it is on one side if the rest
    /// would be too thin.
    fn cut(self, index: usize, planes: &[Plane]) -> [Option<Self>; 2] {
        let plane = &planes[index];
        let (low, high) = self.heights(plane);
        if low >= -THIN {
            return [Some(self), None];
        }
        if high <= THIN {
            return [None, Some(self)];
        }
        let size = (self.max - self.min).length();
        let middle = (self.min + self.max) / 2.0;
        let mut between = Some(Polygon::square(plane, middle, size));
        for side in &self.sides {
            let plane = planes[side.plane];
            let inwards = if side.in_front {
                plane
            } else {
                plane.flipped()
            };
            between = between.and_then(|b| b.in_front(&inwards));
        }
        let between = between.map_or(Vec::new(), |b| b.corners().to_vec());
        [(true, *plane), (false, plane.flipped())].map(|(in_front, plane)| {
            let sides = self.sides.iter().filter_map(|side| {
                let corners = part(&side.corners, &plane);
                (corners.len() >= 3).then_some(Side { corners, ..*side })
            });
            let mut sides: Vec<Side> = sides.collect();
            if between.len() >= 3 {
                sides.push(Side {
                    plane: index,
                    in_front,
                    corners: between.clone(),
                });
            }
            let corners = || sides.iter().flat_map(|side| side.corners.iter().copied());
            let min = corners().reduce(DVec3::min)?;
            let max = corners().reduce(DVec3::max)?;
            Some(Self {
                min,
                max,
                sides,
                is_see_through: self.is_see_through,
            })
        })
    }

    fn touches(&self, min: DVec3, max: DVec3) -> bool {
        self.min.cmplt(max).all() && self.max.cmpgt(min).all()
    }

    fn has(&self, place: DVec3, planes: &[Plane]) -> bool {
        self.touches(place - THIN, place + THIN)
            && self.sides.iter().all(|side| {
                let height = planes[side.plane].height(place);
                (height >= -THIN && side.in_front) || (height <= THIN && !side.in_front)
            })
    }
}

/// The part of a flat convex shape in front of a plane.
fn part(corners: &[DVec3], plane: &Plane) -> Vec<DVec3> {
    let mut part = Vec::with_capacity(corners.len() + 1);
    for (i, &a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let (from, to) = (plane.height(a), plane.height(b));
        if from >= 0.0 {
            part.push(a);
        }
        if (from > 0.0 && to < 0.0) || (from < 0.0 && to > 0.0) {
            part.push(a + (b - a) * (from / (from - to)));
        }
    }
    part
}

fn bounds(corners: &[DVec3]) -> (DVec3, DVec3) {
    let all = corners.iter().copied();
    all.fold((DVec3::MAX, DVec3::MIN), |(min, max), p| {
        (min.min(p), max.max(p))
    })
}

/// Whether it is at an outer side of the map.
fn is_outer(leaf: &Leaf) -> bool {
    leaf.sides.iter().any(|side| side.plane < OUTER)
}

impl Leaves {
    /// `see_through` is as for `hides`, and `areas` how many areas the nodes have.
    pub fn new(
        map: &Map,
        see_through: &[bool],
        (min, max): (DVec3, DVec3),
        nodes: &[Node],
        areas: usize,
    ) -> Self {
        let mut planes: Vec<Plane> = Vec::new();
        for (corner, axes) in [(min, DVec3::AXES), (max, DVec3::AXES)] {
            planes.extend(axes.map(|normal| Plane {
                normal,
                distance: corner.dot(normal),
            }));
        }
        let first_node = planes.len();
        planes.extend(nodes.iter().map(|node| space::plane(&node.plane)));
        let mut cells: Vec<Vec<Leaf>> = vec![Vec::new(); areas];
        let root = match nodes.is_empty() {
            true => Place::Area(0),
            false => Place::Node(0),
        };
        let mut waiting = vec![(root, Leaf::of_box(min, max))];
        while let Some((place, leaf)) = waiting.pop() {
            match place {
                Place::Area(area) => cells[area].push(leaf),
                Place::Node(index) => {
                    let parts = leaf.cut(first_node + index, &planes);
                    let children = nodes[index].children.into_iter().zip(parts);
                    waiting.extend(children.filter_map(|(child, part)| Some((child, part?))));
                }
            }
        }

        // The largest first, because they separate the most.
        let mut brushes: Vec<&Brush> = drawn(map).collect();
        let size = |brush: &&Brush| {
            let (min, max) = brush.bounds();
            (max - min).to_array().into_iter().product::<f32>()
        };
        brushes.sort_by(|a, b| size(b).total_cmp(&size(a)));
        let boxes = |leaves: &[Leaf]| {
            let all = leaves.iter().map(|leaf| (leaf.min, leaf.max));
            all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        };
        let boxes: Vec<_> = cells.iter().map(|cell| boxes(cell)).collect();
        let mut count = cells.iter().map(Vec::len).sum::<usize>();
        let mut work = 0;
        for brush in brushes {
            if count > MAX_LEAVES || work > MAX_WORK {
                break;
            }
            let hides = crate::hides(brush, see_through);
            let first = planes.len();
            planes.extend(brush.faces().iter().map(|face| {
                let plane = space::plane(&face.plane);
                plane.back_by(-GROW)
            }));
            let (min, max) = brush.bounds();
            let (min, max) = (min.as_dvec3() - GROW, max.as_dvec3() + GROW);
            for (cell, around) in cells.iter_mut().zip(&boxes) {
                let is_near = around.is_some_and(|(a, b)| a.cmplt(max).all() && b.cmpgt(min).all());
                if !is_near {
                    continue;
                }
                let before = cell.len();
                work += before;
                let mut new = Vec::new();
                cell.retain_mut(|leaf| {
                    if !leaf.touches(min, max) {
                        return true;
                    }
                    work += brush.faces().len() * 50;
                    let mut outside = Vec::new();
                    let mut inside = Some(leaf.clone());
                    for plane in first..planes.len() {
                        let Some(rest) = inside else { break };
                        let [front, back] = rest.cut(plane, &planes);
                        outside.extend(front);
                        inside = back;
                    }
                    let Some(mut inside) = inside else {
                        return true;
                    };
                    new.append(&mut outside);
                    if !hides {
                        inside.is_see_through = true;
                        new.push(inside);
                    }
                    false
                });
                cell.append(&mut new);
                count = count + cell.len() - before;
            }
        }
        let mut starts = vec![0];
        let mut all = Vec::with_capacity(count);
        for mut cell in cells {
            all.append(&mut cell);
            starts.push(all.len());
        }
        Self {
            planes,
            zones: Vec::new(),
            kinds: Vec::new(),
            all,
            starts,
        }
    }

    /// Finds the zones, and what is open between them. `seeds` are places where an eye or
    /// a light can be, and it can get from there to wherever no shape is in the way. If that
    /// is also around the map, because of a crack or because the map is open, only places
    /// close to what `space` reached from the same seeds count. `None` if it would take too
    /// long, or if there would be more than `most`.
    pub fn connect(
        &mut self,
        map: &Map,
        seeds: &[DVec3],
        space: &Space,
        most: usize,
    ) -> Option<Vec<Opening>> {
        let contacts = self.contacts()?;
        let count = self.all.len();
        let mut spaces = Groups::new(count);
        let mut groups = Groups::new(count);
        for Contact { leaves: [a, b], .. } in &contacts {
            groups.join(*a, *b);
            if self.all[*a].is_see_through == self.all[*b].is_see_through {
                spaces.join(*a, *b);
            }
        }
        let mut is_used = vec![false; count];
        // Something may bring players into a room that no way leads to. Only the space around
        // the map, which reaches its outer sides, is surely empty.
        let mut boxes: BTreeMap<usize, (DVec3, DVec3)> = BTreeMap::new();
        for (i, leaf) in self.all.iter().enumerate() {
            let around = boxes.entry(spaces.first(i)).or_insert((leaf.min, leaf.max));
            *around = (around.0.min(leaf.min), around.1.max(leaf.max));
        }
        for (space, (min, max)) in boxes {
            let has_room = (max - min).cmpge(ROOM).all();
            is_used[space] = has_room && !self.all[space].is_see_through;
        }
        let outer = self
            .all
            .iter()
            .enumerate()
            .filter(|(_, leaf)| is_outer(leaf));
        let outer: BTreeSet<usize> = outer.map(|(leaf, _)| spaces.first(leaf)).collect();
        outer.iter().for_each(|&space| is_used[space] = false);
        for &seed in seeds {
            let near = |&i: &usize| self.all[i].has(seed, &self.planes);
            let at = (0..count)
                .filter(near)
                .filter(|&i| !self.all[i].is_see_through);
            let at: Vec<usize> = at.collect();
            for leaf in at {
                is_used[spaces.first(leaf)] = true;
            }
        }
        let is_leaky = outer.iter().any(|&space| is_used[space]) || space.reached_outside();
        let mut is_used: Vec<bool> = (0..count).map(|i| is_used[spaces.first(i)]).collect();
        if is_leaky && space.spacing() < MAX_SPACING {
            let is_open = |leaf: usize, spaces: &mut Groups| outer.contains(&spaces.first(leaf));
            let is_open: Vec<bool> = (0..count).map(|i| is_open(i, &mut spaces)).collect();
            self.follow_players(map, space, &contacts, &is_open, &mut is_used);
        } else if space.reached_outside() {
            for (leaf, used) in is_used.iter_mut().enumerate() {
                if outer.contains(&spaces.first(leaf)) {
                    *used = true;
                }
            }
        }
        // A window between two rooms belongs to them, but a lid over a yard doesn't.
        let mut is_window = vec![true; count];
        for Contact { leaves, .. } in &contacts {
            for [a, b] in [*leaves, [leaves[1], leaves[0]]] {
                if self.all[a].is_see_through && !self.all[b].is_see_through {
                    is_window[spaces.first(a)] &= is_used[b];
                }
            }
        }
        let has_eyes = |leaf: usize, spaces: &mut Groups| {
            let space = spaces.first(leaf);
            is_used[leaf] || self.all[leaf].is_see_through && is_window[space]
        };
        let has_eyes: Vec<bool> = (0..count).map(|i| has_eyes(i, &mut spaces)).collect();

        let mut areas = vec![0; count];
        for area in 0..self.starts.len() - 1 {
            areas[self.starts[area]..self.starts[area + 1]].fill(area);
        }
        // All in one if there are too many.
        for is_coarse in [false, true] {
            let mut zones = Groups::new(count);
            for Contact { leaves: [a, b], .. } in &contacts {
                if areas[*a] == areas[*b] && has_eyes[*a] == has_eyes[*b] {
                    zones.join(*a, *b);
                }
            }
            let mut of_first = BTreeMap::new();
            self.kinds.clear();
            self.zones.clear();
            for leaf in 0..count {
                let key = match is_coarse {
                    false => (zones.first(leaf), false),
                    true => (areas[leaf], has_eyes[leaf]),
                };
                let group = groups.first(leaf);
                let zone = *of_first.entry(key).or_insert_with(|| {
                    self.kinds.push(Zone {
                        area: areas[leaf],
                        eyes: None,
                        group,
                    });
                    self.kinds.len() - 1
                });
                if has_eyes[leaf] {
                    let Leaf { min, max, .. } = self.all[leaf];
                    let eyes = self.kinds[zone].eyes.get_or_insert((min, max));
                    *eyes = (eyes.0.min(min), eyes.1.max(max));
                }
                self.zones.push(zone);
            }
            if is_coarse {
                let groups = self.kinds.iter_mut();
                groups.for_each(|kind| kind.group = 0);
            }
            if self.kinds.len() <= most {
                break;
            }
        }
        (self.kinds.len() <= most).then(|| self.openings(contacts))
    }

    /// Finds which of the leaves in `is_open` players get to.
    fn follow_players(
        &self,
        map: &Map,
        space: &Space,
        contacts: &[Contact],
        is_open: &[bool],
        is_used: &mut [bool],
    ) {
        let reached: Vec<Option<bool>> = (self.all.iter().zip(is_open))
            .map(|(leaf, is_open)| {
                let is_in = |place| leaf.has(place, &self.planes);
                let reached = || space.has_reached(leaf.min, leaf.max, is_in);
                is_open.then(reached).flatten()
            })
            .collect();
        let mut beside = vec![Vec::new(); self.all.len()];
        for contact in contacts {
            let [a, b] = contact.leaves;
            if is_open[a] && is_open[b] {
                let (min, max) = bounds(contact.polygon.corners());
                let mut sizes = (max - min).to_array();
                sizes.sort_by(f64::total_cmp);
                let is_wide = sizes[1] >= space.spacing();
                beside[a].push((b, is_wide));
                beside[b].push((a, is_wide));
            }
        }
        for (leaf, is_used) in is_used.iter_mut().enumerate() {
            *is_used = if is_open[leaf] {
                reached[leaf] == Some(true)
            } else {
                *is_used
            };
        }
        // Eyes can also be in those that are too small for a point, close to one. These never
        // lead on to where players would have been if they could.
        let near = DVec3::splat(space.spacing() + AROUND);
        let is_near = |leaf: &Leaf| {
            let all = |_| true;
            space.has_reached(leaf.min - near, leaf.max + near, all) == Some(true)
                && self.has_clearance(leaf, map)
        };
        let mut waiting: Vec<usize> = (0..self.all.len()).filter(|&i| is_used[i]).collect();
        while let Some(leaf) = waiting.pop() {
            for &(next, is_wide) in &beside[leaf] {
                let leads_on = match reached[next] {
                    None => is_near(&self.all[next]),
                    Some(_) => is_wide && reached[leaf].is_some(),
                };
                if !is_used[next] && leads_on {
                    is_used[next] = true;
                    waiting.push(next);
                }
            }
        }
        // Cracks that lead nowhere count as well, because each would be a zone of its own.
        let mut rest = Groups::new(self.all.len());
        for (leaf, beside) in beside.iter().enumerate() {
            for &(next, _) in beside {
                if !is_used[leaf] && !is_used[next] {
                    rest.join(leaf, next);
                }
            }
        }
        let mut leads_out = vec![false; self.all.len()];
        for (leaf, reached) in reached.iter().enumerate() {
            leads_out[rest.first(leaf)] |= reached.is_some() || is_outer(&self.all[leaf]);
        }
        for leaf in 0..self.all.len() {
            is_used[leaf] |= is_open[leaf] && !leads_out[rest.first(leaf)];
        }
    }

    /// Whether an eye fits somewhere into a leaf, which may be a crack between two shapes.
    fn has_clearance(&self, leaf: &Leaf, map: &Map) -> bool {
        let corners: Vec<DVec3> = leaf
            .sides
            .iter()
            .flat_map(|s| &s.corners)
            .copied()
            .collect();
        let middle = corners.iter().sum::<DVec3>() / corners.len() as f64;
        let places = corners.iter().map(|&corner| middle.lerp(corner, 0.7));
        places.chain([middle]).any(|place| {
            let (min, max) = (place - CLEARANCE, place + CLEARANCE);
            !drawn(map).any(|brush| {
                let (low, high) = brush.bounds();
                low.as_dvec3().cmplt(max).all()
                    && high.as_dvec3().cmpgt(min).all()
                    && brush.faces().iter().all(|face| {
                        let plane = space::plane(&face.plane);
                        plane.height(place) < plane.normal.abs().dot(DVec3::splat(CLEARANCE))
                    })
            })
        })
    }

    /// Where leaves touch each other.
    fn contacts(&self) -> Option<Vec<Contact>> {
        struct Place<'a> {
            leaf: usize,
            side: &'a Side,
            min: DVec3,
            max: DVec3,
        }
        let mut sides: BTreeMap<usize, [Vec<Place>; 2]> = BTreeMap::new();
        for (leaf, side) in (self.all.iter().enumerate())
            .flat_map(|(i, leaf)| leaf.sides.iter().map(move |side| (i, side)))
        {
            let (min, max) = bounds(&side.corners);
            let of_plane = sides.entry(side.plane).or_default();
            of_plane[usize::from(side.in_front)].push(Place {
                leaf,
                side,
                min,
                max,
            });
        }
        let mut contacts = Vec::new();
        let mut work = 0;
        for (plane, [behind, mut front]) in sides {
            let normal = self.planes[plane].normal;
            // Along the axis that the plane is longest in.
            let axis = match normal.abs() {
                n if n.x <= n.y && n.x <= n.z => 0,
                n if n.y <= n.z => 1,
                _ => 2,
            };
            front.sort_by(|a, b| a.min[axis].total_cmp(&b.min[axis]));
            let longest = front.iter().map(|p| p.max[axis] - p.min[axis]);
            let longest = longest.fold(0.0, f64::max);
            for a in &behind {
                let first = front.partition_point(|b| b.min[axis] < a.min[axis] - longest - THIN);
                for b in &front[first..] {
                    work += 1;
                    if b.min[axis] > a.max[axis] {
                        break;
                    }
                    let apart = a.min.cmpgt(b.max + THIN).any() || b.min.cmpgt(a.max + THIN).any();
                    if apart {
                        continue;
                    }
                    work += 50;
                    let Some(polygon) = overlap(&a.side.corners, &b.side.corners, normal) else {
                        continue;
                    };
                    contacts.push(Contact {
                        leaves: [a.leaf, b.leaf],
                        plane,
                        polygon,
                    });
                }
                if work > MAX_WORK {
                    return None;
                }
            }
        }
        Some(contacts)
    }

    fn openings(&self, contacts: Vec<Contact>) -> Vec<Opening> {
        let mut between: BTreeMap<_, Vec<Polygon>> = BTreeMap::new();
        for contact in contacts {
            let [behind, front] = contact.leaves.map(|leaf| self.zones[leaf]);
            if behind != front {
                let key = (behind, front, contact.plane);
                between.entry(key).or_default().push(contact.polygon);
            }
        }
        let mut openings = Vec::new();
        for ((behind, front, plane), parts) in between {
            let plane = self.planes[plane];
            for polygon in split::joined(parts, &plane) {
                for (from, to, plane) in [(behind, front, plane), (front, behind, plane.flipped())]
                {
                    openings.push(Opening {
                        from,
                        to,
                        polygon,
                        plane,
                    });
                }
            }
        }
        openings
    }

    fn of_area(&self, area: usize) -> std::ops::Range<usize> {
        self.starts[area]..self.starts[area + 1]
    }

    /// The zone that a place in an area is in. `None` if it is in a shape.
    pub fn zone(&self, area: usize, place: DVec3) -> Option<usize> {
        let leaf = self
            .of_area(area)
            .find(|&i| self.all[i].has(place, &self.planes))?;
        Some(self.zones[leaf])
    }

    /// The zones with eyes that have a part in a box in an area.
    pub fn zones_in(&self, area: usize, (min, max): (DVec3, DVec3)) -> BTreeSet<usize> {
        let leaves = self
            .of_area(area)
            .filter(|&i| self.all[i].touches(min, max));
        let zones = leaves.map(|i| self.zones[i]);
        zones
            .filter(|&zone| self.kinds[zone].eyes.is_some())
            .collect()
    }

    /// Whether the front of a flat convex surface in an area borders on any of some zones.
    pub fn borders(
        &self,
        area: usize,
        corners: &[DVec3],
        normal: DVec3,
        zones: impl Fn(usize) -> bool,
    ) -> bool {
        let corners: Vec<DVec3> = corners.iter().map(|&c| c + normal * LIFT).collect();
        let (min, max) = bounds(&corners);
        self.of_area(area).any(|i| {
            let leaf = &self.all[i];
            if !zones(self.zones[i]) || !leaf.touches(min - THIN, max + THIN) {
                return false;
            }
            let mut left = corners.clone();
            for side in &leaf.sides {
                let plane = self.planes[side.plane];
                let inwards = if side.in_front {
                    plane
                } else {
                    plane.flipped()
                };
                left = part(&left, &inwards);
                if left.len() < 3 {
                    return false;
                }
            }
            area_of(&left) > NOTHING
        })
    }
}

fn area_of(corners: &[DVec3]) -> f64 {
    let pairs = corners[1..].windows(2);
    let double = pairs.map(|p| (p[0] - corners[0]).cross(p[1] - corners[0]));
    double.sum::<DVec3>().length() / 2.0
}

/// What two convex shapes on the same plane have in common.
fn overlap(a: &[DVec3], b: &[DVec3], normal: DVec3) -> Option<Polygon> {
    let middle = b.iter().sum::<DVec3>() / b.len() as f64;
    let mut left = a.to_vec();
    for (i, &corner) in b.iter().enumerate() {
        let along = b[(i + 1) % b.len()] - corner;
        let across = along.cross(normal);
        let length = across.length();
        if length < 1e-9 {
            continue;
        }
        let normal = across / length;
        let plane = Plane {
            normal,
            distance: normal.dot(corner),
        };
        let inwards = match plane.height(middle) >= 0.0 {
            true => plane,
            false => plane.flipped(),
        };
        left = part(&left, &inwards);
        if left.len() < 3 {
            return None;
        }
    }
    let has_area = area_of(&left) > NO_AREA;
    // With too many corners, a box around it does as well.
    let polygon = || {
        Polygon::new(left.iter().copied()).unwrap_or_else(|| {
            let first = Polygon::new(left[..3].iter().copied()).expect("three corners fit");
            let second = |i: usize| Polygon::new(left[i..i + 3].iter().copied());
            let others = (0..left.len() - 2).filter_map(second);
            others.fold(first, |all, more| all.around(&more, normal))
        })
    };
    has_area.then(polygon)
}
