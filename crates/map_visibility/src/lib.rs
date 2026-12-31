// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which parts of a map can be seen from where, so that a client can skip what
//! is hidden and a server can keep it secret.
//!
//! The map is split into areas by planes that run inside its walls. Whatever
//! the walls leave open on such a plane connects two areas, and an area is
//! visible if a straight line can lead there through those openings. Nothing in
//! a map has to help with that. Mistakes in the choice of planes, unusual shapes
//! and limits on the work only make areas larger or let them see more.
//!
//! What holds for all of it: gaps narrower than 0.2 mm count as closed, and the
//! eye must not be inside a shape that hides something, because it would look
//! out through the back of it.

mod areas;
mod file;
mod flow;
mod polygon;
mod space;
mod split;

pub use areas::Areas;

use glam::Vec3;
use map_api::{Brush, Face, Map, Plane};
use polygon::Polygon;
use space::Space;

pub const MAX_AREAS: usize = 1024;
/// How far something may be past the edge of an area and still not count as in
/// it, in metres.
const NEAR: f32 = 1e-3;

/// The visible parts of a map. It needs at most about 150 kB.
#[derive(Clone, Debug)]
pub struct Visibility {
    /// The smallest box around the map.
    min: Vec3,
    max: Vec3,
    /// Whether nothing can be seen through each side of that box, as in `split::Split`.
    closed: [bool; 6],
    /// The first one is the root. Without any, there is only area 0.
    nodes: Vec<Node>,
    /// For each area, those that can be seen from it.
    visible: Vec<Areas>,
}

#[derive(Clone, Debug)]
struct Node {
    plane: Plane,
    /// In front of the plane and behind it.
    children: [Place; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// Index into `Visibility::nodes`, always later than the parent.
    Node(usize),
    /// Index into `Visibility::visible`.
    Area(usize),
}

/// Whether a shape hides what is behind it. `see_through` says for each of the
/// map's textures whether anything behind it can be seen.
pub fn hides(brush: &Brush, see_through: &[bool]) -> bool {
    let is_see_through = |face: &Face| see_through.get(face.paint.texture) == Some(&true);
    !brush.faces().iter().any(is_see_through)
}

/// A place where the map is open to the outside: just inside the hole, on the
/// shortest way out from a spawn. `None` also if nothing surrounds that way on
/// four sides, because such a map is meant to be open. Holes less than 0.25
/// metres wide can be missed, and wider ones in maps of more than 60,000 cubic
/// metres.
pub fn find_leak(map: &Map) -> Option<Vec3> {
    let leak = Space::new(map)?.leak()?;
    Some(leak.as_vec3())
}

/// A map that is a single area.
impl Default for Visibility {
    fn default() -> Self {
        Self {
            min: Vec3::ZERO,
            max: Vec3::ZERO,
            closed: [false; 6],
            nodes: Vec::new(),
            visible: vec![Areas::from_iter([0])],
        }
    }
}

/// Which places players can reach, as something to compare. It is all that
/// [`Visibility::new`] takes from the spawns of a map.
pub fn reached(map: &Map) -> Vec<u8> {
    Space::new(map).map_or(Vec::new(), |space| space.reached_bits())
}

impl Visibility {
    /// Takes some seconds at most, whatever the map is like. `see_through` is as
    /// for [`hides`].
    pub fn new(map: &Map, see_through: &[bool]) -> Self {
        let bounds = map.brushes.iter().map(Brush::bounds);
        let bounds = bounds.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (min, max) = bounds.unwrap_or_default();
        let mut visibility = Self {
            min,
            max,
            ..Self::default()
        };
        let Some(space) = Space::new(map) else {
            tracing::warn!("the map is too crowded to find what is hidden, so all of it is drawn");
            return visibility;
        };
        let occluders = map.brushes.iter().filter(|b| hides(b, see_through));
        let occluders: Vec<&Brush> = occluders.collect();
        let split = split::split((min.as_dvec3(), max.as_dvec3()), &occluders, &space);
        visibility.visible = flow::visible(&split.openings, &split.areas);
        visibility.nodes = split.nodes;
        visibility.closed = split.closed;
        tracing::info!(
            areas = split.areas.len(),
            openings = split.openings.len() / 2,
            "found what is visible from where"
        );
        visibility
    }

    /// The height of the lowest point of the map.
    pub fn lowest(&self) -> f32 {
        self.min.z
    }

    /// The number of areas.
    pub fn areas(&self) -> usize {
        self.visible.len()
    }

    /// The areas of which anything can be seen from anywhere in this one. An area
    /// that sees another is also seen by it.
    pub fn visible(&self, from: usize) -> &Areas {
        &self.visible[from]
    }

    /// The area that a point is in. `None` outside of the map, from where
    /// everything may be visible.
    pub fn area(&self, point: Vec3) -> Option<usize> {
        if !(point.cmpge(self.min).all() && point.cmple(self.max).all()) {
            return None;
        }
        let mut place = self.root();
        loop {
            match place {
                Place::Area(area) => return Some(area),
                Place::Node(index) => {
                    let node = &self.nodes[index];
                    let height = space::plane(&node.plane).height(point.as_dvec3());
                    place = node.children[usize::from(height < 0.0)];
                }
            }
        }
    }

    /// Whether any part of a box may be visible from a point.
    pub fn sees_box(&self, eye: Vec3, min: Vec3, max: Vec3) -> bool {
        let Some(from) = self.area(eye) else {
            return true;
        };
        if !(min.cmpge(self.min).all() && max.cmple(self.max).all()) {
            return true;
        }
        self.touches(min, max, |area| self.visible[from].has(area))
    }

    /// The areas of which anything may be visible from an eye, or from where it can get in
    /// a box around it on a straight line. That is all of them if the eye is or can get
    /// outside of the map.
    pub fn seen_around(&self, eye: Vec3, min: Vec3, max: Vec3) -> Areas {
        let from = self.area(eye).filter(|_| self.keeps_in(min, max));
        let Some(from) = from else {
            return (0..self.areas()).collect();
        };
        let mut seen = self.visible[from];
        self.touches(min, max, |area| {
            if self.visible[from].has(area) {
                seen = seen.or(&self.visible[area]);
            }
            false
        });
        seen
    }

    /// Whether any part of a box may be visible to someone who sees these areas.
    pub fn shows_box(&self, seen: &Areas, min: Vec3, max: Vec3) -> bool {
        !self.keeps_in(min, max) || self.touches(min, max, |area| seen.has(area))
    }

    /// Whether nobody in the map sees what is outside of it in a box, because the box only
    /// reaches out through sides that are closed.
    fn keeps_in(&self, min: Vec3, max: Vec3) -> bool {
        let (low, high) = ((min - self.min).to_array(), (self.max - max).to_array());
        let mut sides = low.into_iter().chain(high).zip(self.closed);
        let is_finite = min.is_finite() && max.is_finite();
        is_finite && sides.all(|(room, closed)| room >= 0.0 || closed)
    }

    /// Whether `is_it` holds for any area that a box is in, or almost.
    fn touches(&self, min: Vec3, max: Vec3, mut is_it: impl FnMut(usize) -> bool) -> bool {
        let (middle, half) = ((min + max) / 2.0, (max - min) / 2.0 + NEAR);
        let mut waiting = vec![self.root()];
        while let Some(place) = waiting.pop() {
            match place {
                Place::Area(area) if is_it(area) => return true,
                Place::Area(_) => {}
                Place::Node(index) => {
                    let Node { plane, children } = &self.nodes[index];
                    let height = plane.normal.dot(middle) - plane.distance;
                    let reach = plane.normal.abs().dot(half);
                    waiting.extend((height > -reach).then_some(children[0]));
                    waiting.extend((height < reach).then_some(children[1]));
                }
            }
        }
        false
    }

    /// The areas that a flat convex shape is in, or all of them if it reaches out of
    /// the map, as water can.
    pub fn areas_of(&self, corners: &[Vec3]) -> Areas {
        let is_inside = |c: &Vec3| c.cmpge(self.min - NEAR).all() && c.cmple(self.max + NEAR).all();
        if !corners.iter().all(is_inside) {
            return (0..self.areas()).collect();
        }
        let Some(polygon) = Polygon::new(corners.iter().map(|c| c.as_dvec3())) else {
            return (0..self.areas()).collect();
        };
        let areas = split::spread(&self.nodes, self.root(), &polygon, f64::from(NEAR));
        areas.into_iter().map(|(area, _)| area).collect()
    }

    fn root(&self) -> Place {
        match self.nodes.is_empty() {
            true => Place::Area(0),
            false => Place::Node(0),
        }
    }
}
