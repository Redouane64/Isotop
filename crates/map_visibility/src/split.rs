// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Splits a map into areas with planes that run inside its walls. What the
//! shapes leave open on such a plane, such as a doorway, is an opening.

use crate::polygon::{Plane, Polygon};
use crate::space::{self, Space};
use crate::{MAX_AREAS, Node, Place};
use glam::DVec3;
use map_api::Brush;
use std::collections::{BTreeMap, VecDeque};

/// Two shapes count as touching up to twice this distance. It is the tolerance
/// for corners in `map_api`, and larger than what rounding does to 1,000 metres.
pub const TOUCHING: f64 = 1e-4;
/// The least share of a plane that walls have to take, compared with what is open
/// for players.
const MIN_COVERED: f64 = 0.5;
/// Known places on each side of a plane, and how far from it, in metres. Anything
/// thinner is not worth an area.
const MIN_PLACES: usize = 4;
const MIN_DEPTH: f64 = 0.25;
/// Samples of where players can be and of unused space, each for the whole map.
const PLACES: usize = 32_768;
/// How many of them are looked at for one plane.
const FEW_PLACES: usize = 1000;
/// A plane this good is taken without looking for a better one: 0.85 of it is wall,
/// and players can be on both sides.
const GOOD: f64 = 1.85;
/// How many planes are compared for each split.
const MAX_PLANES: usize = 24;
/// Samples on a plane, and the closest that they are, in metres.
const SAMPLES: f64 = 512.0;
const MIN_STEP: f64 = 0.2;
/// How far inside of the map its outer sides are checked for openings, in metres.
const INSIDE: f64 = 1e-3;
/// Openings on one plane. More are joined.
const MAX_PIECES: usize = 16;
/// How often a sample may be compared with a shape, for the whole map. That is
/// about three seconds.
const MAX_WORK: usize = 400_000_000;
/// How many lids cut a map, and the smallest, in square metres.
const MAX_LIDS: usize = 6;
const MIN_LID: f64 = 9.0;

struct Solid {
    planes: Vec<Plane>,
    corners: Vec<DVec3>,
}

/// A plane in the middle of a wall.
#[derive(Clone)]
struct Middle {
    plane: Plane,
    /// The numbers that `plane` comes from, for the finished node.
    exact: map_api::Plane,
    /// How much of it that wall covers.
    area: f64,
    /// Half as thick as the wall.
    half: f64,
    solid: usize,
}

/// Something to split.
struct Cell {
    /// Where the finished area goes: a node, and which of its children.
    parent: Option<(usize, usize)>,
    /// It is in front of all these.
    planes: Vec<Plane>,
    solids: Vec<usize>,
    /// Places in it where players can be.
    reached: Vec<DVec3>,
    /// Places in it that are neither that nor in a shape.
    unused: Vec<DVec3>,
    /// How many of the lids have been tried.
    lids: usize,
}

/// The nodes come before their children.
pub struct Split {
    pub nodes: Vec<Node>,
    /// How many areas there are.
    pub areas: usize,
    /// Whether walls cover all of each outer side of the map: the lowest x, y and z, and
    /// then the highest.
    pub closed: [bool; 6],
}

pub fn split(
    bounds: (DVec3, DVec3),
    occluders: &[&Brush],
    see_through: &[&Brush],
    space: &Space,
) -> Split {
    let solids: Vec<Solid> = occluders.iter().map(|b| Solid::new(b)).collect();
    let middles = (occluders.iter().zip(&solids).enumerate())
        .flat_map(|(i, (brush, solid))| middles(i, brush, solid))
        .collect();
    let mut splitter = Splitter {
        middle: (bounds.0 + bounds.1) / 2.0,
        half: (bounds.1 - bounds.0).length(),
        solids,
        middles,
        lids: lids(see_through, space),
        space,
        work: 0,
    };
    splitter.split(bounds)
}

impl Solid {
    fn new(brush: &Brush) -> Self {
        let faces = brush.faces().iter();
        let corners = faces.clone().flat_map(|f| f.corners());
        Self {
            planes: faces.map(|f| space::plane(&f.plane)).collect(),
            corners: corners.map(|c| c.as_dvec3()).collect(),
        }
    }

    fn crosses(&self, plane: &Plane) -> bool {
        let (low, high) = plane.heights(&self.corners);
        low < 0.0 && high > 0.0
    }

    /// The edges of what it covers on another plane, with the outside in front.
    /// `None` if that is nothing.
    fn outline(&self, plane: &Plane) -> Option<Vec<Plane>> {
        let mut edges = Vec::with_capacity(self.planes.len());
        for side in &self.planes {
            let cosine = side.normal.dot(plane.normal);
            let across = side.normal - plane.normal * cosine;
            let distance = side.distance - cosine * plane.distance;
            let length = across.length();
            if length > 1e-6 {
                edges.push(Plane {
                    normal: across / length,
                    distance: distance / length + TOUCHING,
                });
            } else if distance < 0.0 {
                return None; // The plane is outside of this side everywhere.
            }
        }
        Some(edges)
    }
}

/// The planes halfway between each side of a wall and the corner furthest from it.
fn middles(solid: usize, brush: &Brush, shape: &Solid) -> Vec<Middle> {
    let mut middles: Vec<Middle> = Vec::new();
    for side in &shape.planes {
        let (low, high) = side.heights(&shape.corners);
        let mut exact = map_api::Plane {
            normal: side.normal.as_vec3(),
            distance: (side.distance + (low + high) / 2.0) as f32,
        };
        // The two sides of a wall give the same plane.
        let numbers = exact.normal.to_array();
        if numbers.into_iter().find(|n| n.abs() > 1e-3) < Some(0.0) {
            (exact.normal, exact.distance) = (-exact.normal, -exact.distance);
        }
        let plane = space::plane(&exact);
        let is_known = |m: &Middle| {
            m.plane.normal.distance(plane.normal) < 1e-3
                && (m.plane.distance - plane.distance).abs() < 1e-3
        };
        if high - low < 0.01 || middles.iter().any(is_known) {
            continue;
        }
        let (min, max) = brush.bounds();
        let size = f64::from((max - min).length());
        let mut polygon = Some(Polygon::square(&plane, shape.corners[0], size));
        for edge in shape.outline(&plane).unwrap_or_default() {
            polygon = polygon.and_then(|p| p.in_front(&edge.flipped()));
        }
        middles.extend(polygon.map(|p| Middle {
            plane,
            exact,
            area: p.area(),
            half: (high - low) / 2.0,
            solid,
        }));
    }
    middles
}

/// Sides of see-through shapes that close off where players can be, such as the lid over an
/// open yard. Whoever looks out through one only sees what is beyond its plane. So areas
/// that end there spare everything before it, such as the outer walls of all rooms.
fn lids(see_through: &[&Brush], space: &Space) -> Vec<Middle> {
    let mut lids: Vec<Middle> = Vec::new();
    let out = MIN_DEPTH + space.spacing();
    for (solid, brush) in see_through.iter().enumerate() {
        let shape = Solid::new(brush);
        for face in brush.faces() {
            let corners = face.corners().iter().map(|corner| corner.as_dvec3());
            let Some(polygon) = Polygon::new(corners) else {
                continue;
            };
            let plane = space::plane(&face.plane);
            let middle = polygon.corners().iter().sum::<DVec3>() / polygon.corners().len() as f64;
            let beyond = shape
                .corners
                .iter()
                .map(|&c| plane.height(c))
                .fold(0.0, f64::min);
            let places = polygon
                .corners()
                .iter()
                .map(|&corner| corner.lerp(middle, 0.5));
            let is_lid = places.chain([middle]).any(|place| {
                space.is_reached(place + plane.normal * out)
                    && !space.is_reached(place + plane.normal * (beyond - out))
            });
            let lid = Middle {
                plane,
                exact: face.plane,
                area: polygon.area(),
                half: 0.0,
                solid,
            };
            let same = |other: &Middle| {
                let turn = other.plane.normal.dot(plane.normal);
                turn.abs() > 0.9999
                    && (other.plane.distance - plane.distance * turn).abs() < MIN_DEPTH / 2.0
            };
            if is_lid && lid.area >= MIN_LID && !lids.iter().any(same) {
                lids.push(lid);
            }
        }
    }
    lids.sort_by(|a, b| b.area.total_cmp(&a.area));
    lids.truncate(MAX_LIDS);
    lids
}

struct Splitter<'a> {
    middle: DVec3,
    /// Half as wide as a square that reaches past the map from anywhere in it.
    half: f64,
    solids: Vec<Solid>,
    middles: Vec<Middle>,
    lids: Vec<Middle>,
    space: &'a Space,
    work: usize,
}

impl Splitter<'_> {
    fn split(&mut self, bounds: (DVec3, DVec3)) -> Split {
        let axes = [DVec3::X, DVec3::Y, DVec3::Z].into_iter();
        let low = axes.clone().map(|normal| Plane {
            normal,
            distance: bounds.0.dot(normal),
        });
        let high = axes.map(|normal| Plane {
            normal: -normal,
            distance: -bounds.1.dot(normal),
        });
        let walls: Vec<Plane> = low.chain(high).collect();
        let inside = |p: &DVec3| p.cmpge(bounds.0).all() && p.cmple(bounds.1).all();
        let mut reached = self.space.reached(PLACES);
        let mut unused = self.space.unused(PLACES);
        reached.retain(inside);
        unused.retain(inside);
        let mut waiting = VecDeque::from([Cell {
            parent: None,
            planes: walls.clone(),
            solids: (0..self.solids.len()).collect(),
            reached,
            unused,
            lids: 0,
        }]);
        let mut nodes: Vec<Node> = Vec::new();
        let mut areas = 0;
        // The oldest first, so that all parts of a large map get their share.
        while let Some(mut cell) = waiting.pop_front() {
            let parent = cell.parent;
            let room = nodes.len() + 1 < MAX_AREAS / 2;
            let place = match room
                .then(|| self.lid(&mut cell).or_else(|| self.choose(&cell)))
                .flatten()
            {
                None => {
                    areas += 1;
                    Place::Area(areas - 1)
                }
                Some(Middle { plane, exact, .. }) => {
                    let index = nodes.len();
                    nodes.push(Node {
                        plane: exact,
                        children: [Place::Area(0); 2],
                    });
                    waiting.extend(self.halves(cell, index, &plane));
                    Place::Node(index)
                }
            };
            if let Some((node, child)) = parent {
                nodes[node].children[child] = place;
            }
        }
        let whole = Cell {
            parent: None,
            solids: (0..self.solids.len()).collect(),
            planes: walls.clone(),
            reached: Vec::new(),
            unused: Vec::new(),
            lids: 0,
        };
        let closed = std::array::from_fn(|side| {
            let inside = walls[side].back_by(-INSIDE);
            // Often a few places show at once that it is open.
            let mut samples = self.samples(&whole, &inside).unwrap_or_default();
            for outline in (self.crossing(&whole, &inside)).filter_map(|s| s.outline(&inside)) {
                samples.retain(|p| outline.iter().any(|edge| edge.height(*p) > 0.0));
            }
            samples.is_empty() && self.holes(&whole, &inside).is_empty()
        });
        Split {
            nodes,
            areas,
            closed,
        }
    }

    /// The next lid whose plane leads through a cell.
    fn lid(&self, cell: &mut Cell) -> Option<Middle> {
        while let Some(lid) = self.lids.get(cell.lids) {
            cell.lids += 1;
            if self
                .slice(cell, &lid.plane)
                .is_some_and(|slice| slice.area() > MIN_COVERED)
            {
                return Some(lid.clone());
            }
        }
        None
    }

    /// The plane that leaves the least open between places that players can reach.
    fn choose(&mut self, cell: &Cell) -> Option<Middle> {
        // Walls in the same plane count together, if they are equally thick.
        let mut planes: BTreeMap<[i64; 5], (f64, &Middle)> = BTreeMap::new();
        let mut here = vec![false; self.solids.len()];
        cell.solids.iter().for_each(|&i| here[i] = true);
        for middle in self.middles.iter().filter(|m| here[m.solid]) {
            let Plane { normal, distance } = middle.plane;
            let [x, y, z] = (normal * 1000.0).round().to_array().map(|n| n as i64);
            let [d, h] = [distance, middle.half].map(|n| (n * 100.0).round() as i64);
            let key = [x, y, z, d, h];
            let same = planes.entry(key).or_insert((0.0, middle));
            same.0 += middle.area;
        }
        self.work += self.middles.len();
        let mut planes: Vec<(f64, Middle)> = (planes.into_values())
            .map(|(area, middle)| (area, middle.clone()))
            .collect();
        planes.sort_by(|a, b| b.0.total_cmp(&a.0));

        let some = |places: &[DVec3]| -> Vec<DVec3> {
            let every = places.len().div_ceil(FEW_PLACES).max(1);
            places.iter().step_by(every).copied().collect()
        };
        let (reached, unused) = (some(&cell.reached), some(&cell.unused));
        let mut best = None;
        let mut compared = 0;
        for (_, middle) in planes {
            let Middle { plane, half, .. } = middle;
            if compared == MAX_PLANES || self.work > MAX_WORK {
                break;
            }
            self.work += reached.len() + unused.len();
            let sides = [plane, plane.flipped()];
            let [front, back] = count(&reached, &plane);
            let shared = front.min(back);
            // A room gets rid of the unused space around it last, because that
            // takes many areas. It would otherwise see its neighbors through it.
            let is_shared = shared >= MIN_PLACES;
            let rest = &sides[usize::from(back < front)];
            if front.max(back) < MIN_PLACES || !is_shared && count(&unused, rest)[0] < MIN_PLACES {
                continue;
            }
            compared += 1;
            let covered = self.covered(cell, &plane, half);
            // Of two that are nearly as good, the more even one.
            let even = shared as f64 / reached.len() as f64;
            let score = covered + 0.1 * even + if is_shared { 1.0 } else { 0.0 };
            if covered >= MIN_COVERED && best.as_ref().is_none_or(|(other, _)| score > *other) {
                best = Some((score, middle));
            }
            if score > GOOD {
                break;
            }
        }
        best.map(|(_, middle)| middle)
    }

    /// The part of a cell that is on the plane.
    fn slice(&self, cell: &Cell, plane: &Plane) -> Option<Polygon> {
        let whole = Polygon::square(plane, self.middle, self.half);
        let mut walls = cell.planes.iter();
        walls.try_fold(whole, |slice, wall| slice.in_front(wall))
    }

    fn crossing<'a>(&'a self, cell: &'a Cell, plane: &'a Plane) -> impl Iterator<Item = &'a Solid> {
        let solids = cell.solids.iter().map(|&i| &self.solids[i]);
        solids.filter(|solid| solid.crosses(plane))
    }

    /// Places in a grid on the part of a cell that is on the plane.
    fn samples(&self, cell: &Cell, plane: &Plane) -> Option<Vec<DVec3>> {
        let slice = self.slice(cell, plane)?;
        let (u, v) = plane.normal.any_orthonormal_pair();
        let range = |axis: DVec3| {
            let zero = Plane {
                normal: axis,
                distance: 0.0,
            };
            zero.heights(slice.corners())
        };
        let ((left, right), (low, high)) = (range(u), range(v));
        let step = ((right - left) * (high - low) / SAMPLES).sqrt();
        let step = step.max(MIN_STEP);
        let count = |size: f64| (size / step).ceil() as usize;
        let start = plane.normal * plane.distance + u * left + v * low;
        let mut samples = Vec::new();
        for i in 0..count(right - left) {
            for j in 0..count(high - low) {
                let place = |n: usize| (n as f64 + 0.5) * step;
                samples.push(start + u * place(i) + v * place(j));
            }
        }
        samples.retain(|p| cell.planes.iter().all(|wall| wall.height(*p) >= 0.0));
        Some(samples)
    }

    /// How much of the plane is wall, as a share of that and what is open.
    /// Neither counts where no player gets, and nor does what goes on inside of
    /// shapes behind the plane, such as in a floor. An estimate from samples.
    fn covered(&mut self, cell: &Cell, plane: &Plane, half: f64) -> f64 {
        let Some(mut samples) = self.samples(cell, plane) else {
            return 0.0;
        };
        let mut work = samples.len();
        let to_side = plane.normal * (half + self.space.spacing());
        let is_reached = |p: DVec3| self.space.is_reached(p);
        let mut wall = 0;
        for outline in self.crossing(cell, plane).filter_map(|s| s.outline(plane)) {
            work += samples.len() + outline.len();
            samples.retain(|&p| {
                let is_open = outline.iter().any(|edge| edge.height(p) > 0.0);
                let is_wall = || is_reached(p + to_side) || is_reached(p - to_side);
                wall += usize::from(!is_open && is_wall());
                is_open
            });
        }
        samples.retain(|p| is_reached(*p));
        self.work += work + cell.solids.len();
        wall as f64 / (wall + samples.len()).max(1) as f64
    }

    /// What the shapes leave open on a plane through a cell. Never less than
    /// that, but it can be more.
    fn holes(&mut self, cell: &Cell, plane: &Plane) -> Vec<Polygon> {
        let mut holes: Vec<Polygon> = self.slice(cell, plane).into_iter().collect();
        let mut work = cell.solids.len();
        for solid in self.crossing(cell, plane) {
            if self.work + work > MAX_WORK {
                break;
            }
            let Some(outline) = solid.outline(plane) else {
                continue;
            };
            let mut open = Vec::new();
            for hole in holes {
                let touches = |edge: &Plane| hole.in_front(&edge.flipped()).is_some();
                if !outline.iter().all(touches) {
                    open.push(hole);
                    continue;
                }
                let mut rest = Some(hole);
                for edge in &outline {
                    let Some(left) = rest else { break };
                    open.extend(left.in_front(edge));
                    rest = left.in_front(&edge.flipped());
                }
            }
            holes = open;
            work += join(&mut holes, plane);
        }
        self.work += work;
        holes
    }

    fn halves(&self, cell: Cell, node: usize, plane: &Plane) -> [Cell; 2] {
        [(0, *plane), (1, plane.flipped())].map(|(child, side)| {
            let solids = cell.solids.iter().copied();
            let part = |places: &[DVec3]| {
                let places = places.iter().copied();
                places.filter(|p| side.height(*p) > 0.0).collect()
            };
            Cell {
                parent: Some((node, child)),
                planes: cell.planes.iter().copied().chain([side]).collect(),
                solids: solids
                    .filter(|&i| side.heights(&self.solids[i].corners).1 > 0.0)
                    .collect(),
                reached: part(&cell.reached),
                unused: part(&cell.unused),
                lids: cell.lids,
            }
        })
    }
}

/// How many places are in front of a plane, and how many behind it.
fn count(places: &[DVec3], plane: &Plane) -> [usize; 2] {
    let heights = places.iter().map(|p| plane.height(*p));
    heights.fold([0; 2], |[front, back], height| {
        let is_front = usize::from(height > MIN_DEPTH);
        let is_back = usize::from(height < -MIN_DEPTH);
        [front + is_front, back + is_back]
    })
}

/// Joins pieces that are one simple shape together, and more if there are many.
/// Returns about how much work that was, compared with looking at a sample.
fn join(pieces: &mut Vec<Polygon>, plane: &Plane) -> usize {
    let mut work = 0;
    loop {
        work += pieces.len() * pieces.len() * 50;
        let mut best: Option<(f64, usize, usize, Polygon)> = None;
        for (i, a) in pieces.iter().enumerate() {
            for (j, b) in pieces.iter().enumerate().skip(i + 1) {
                let both = a.around(b, plane.normal);
                let more = both.area() - a.area() - b.area();
                if best.as_ref().is_none_or(|(least, ..)| more < *least) {
                    best = Some((more, i, j, both));
                }
            }
        }
        match best {
            Some((more, i, j, both)) if more < 1e-3 || pieces.len() > MAX_PIECES => {
                pieces.swap_remove(j);
                pieces[i] = both;
            }
            _ => return work,
        }
    }
}

/// Parts are joined if less than this share of the result is not open. A view goes through
/// fewer openings then, which saves far more work than it loses.
const WASTE: f64 = 0.2;
/// With more parts on one plane, or more pieces of them, all are joined.
const MAX_PARTS: usize = 1000;
const MAX_JOINED: usize = 64;

/// Few convex shapes that hold all parts of a plane that are open.
pub fn joined(parts: Vec<Polygon>, plane: &Plane) -> Vec<Polygon> {
    let bounds = |p: &Polygon| {
        let corners = p.corners().iter().copied();
        corners.fold((DVec3::MAX, DVec3::MIN), |(min, max), c| {
            (min.min(c), max.max(c))
        })
    };
    let mut pieces: Vec<Polygon> = Vec::new();
    let all = |parts: Vec<Polygon>| {
        let all = parts.into_iter().reduce(|a, b| a.around(&b, plane.normal));
        all.into_iter().collect()
    };
    if parts.len() > MAX_PARTS {
        return all(parts);
    }
    // The next one is often beside the last.
    let waste = |a: &Polygon, b: &Polygon| {
        let both = a.around(b, plane.normal);
        (
            (both.area() - a.area() - b.area()) / both.area().max(1e-12),
            both,
        )
    };
    for part in parts {
        let (min, max) = bounds(&part);
        let near = pieces.iter().enumerate().filter(|(_, piece)| {
            let (low, high) = bounds(piece);
            (low - TOUCHING).cmple(max).all() && (high + TOUCHING).cmpge(min).all()
        });
        let found = near.map(|(i, piece)| (i, waste(piece, &part)));
        match found.min_by(|a, b| a.1.0.total_cmp(&b.1.0)) {
            Some((i, (share, both))) if share < WASTE => pieces[i] = both,
            _ => pieces.push(part),
        }
    }
    if pieces.len() > MAX_JOINED {
        return all(pieces);
    }
    while pieces.len() > 1 {
        let mut best: Option<(f64, usize, usize, Polygon)> = None;
        for (i, a) in pieces.iter().enumerate() {
            for (j, b) in pieces.iter().enumerate().skip(i + 1) {
                let (share, both) = waste(a, b);
                if best.as_ref().is_none_or(|(least, ..)| share < *least) {
                    best = Some((share, i, j, both));
                }
            }
        }
        match best {
            Some((share, i, j, both)) if share < WASTE || pieces.len() > MAX_PIECES => {
                pieces.swap_remove(j);
                pieces[i] = both;
            }
            _ => break,
        }
    }
    pieces
}

/// The areas below a node that a polygon is in, each with its part. The parts
/// reach over the edge by `margin`. If it is negative, parts that are narrower
/// than that are left out instead.
pub fn spread(
    nodes: &[Node],
    from: Place,
    polygon: &Polygon,
    margin: f64,
) -> Vec<(usize, Polygon)> {
    let mut areas = Vec::new();
    let mut waiting = vec![(from, *polygon)];
    while let Some((place, polygon)) = waiting.pop() {
        let node = match place {
            Place::Area(area) => {
                areas.push((area, polygon));
                continue;
            }
            Place::Node(index) => &nodes[index],
        };
        let plane = space::plane(&node.plane);
        let (low, high) = plane.heights(polygon.corners());
        let [front, back] = node.children;
        if low > margin {
            waiting.push((front, polygon));
        } else if high < -margin {
            waiting.push((back, polygon));
        } else {
            let part = |plane: Plane| polygon.in_front(&plane.back_by(margin.max(0.0)));
            waiting.extend(part(plane).map(|p| (front, p)));
            waiting.extend(part(plane.flipped()).map(|p| (back, p)));
        }
    }
    areas
}
