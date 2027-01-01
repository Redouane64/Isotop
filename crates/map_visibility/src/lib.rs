// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which parts of a map can be seen from where, so that a client can skip what
//! is hidden and a server can keep it secret.
//!
//! The map is split into areas by planes that run inside its walls. Whatever
//! the walls leave open on such a plane connects two areas, and an area is
//! visible if a straight line can lead there through those openings. Nothing in
//! a map has to help with that. An area can hold parts that walls separate, such as
//! a room and the empty space above its ceiling. Each of them counts for itself,
//! because views from where nobody is would show far too much. Mistakes in the choice of planes, unusual shapes
//! and limits on the work only make areas larger or let them see more.
//!
//! What holds for all of it: gaps narrower than 2 mm count as closed, and the
//! eye must not be inside a shape that hides something, because it would look
//! out through the back of it.

mod areas;
mod file;
mod flow;
mod leaves;
mod polygon;
mod space;
mod split;

pub use areas::Areas;

use glam::{DVec3, Vec3};
use leaves::{Leaves, Zone};
use map_api::{Brush, Face, Map, Plane};
use polygon::Polygon;
use space::Space;

/// Of what `Areas` holds. A map has at most half as many areas, each with room for two
/// parts that walls separate.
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
    /// The same only for places where someone can be.
    eyes: Vec<Eyes>,
}

/// What can be seen from the part of an area where someone can be.
#[derive(Clone, Copy, Debug, Default)]
struct Eyes {
    /// The box around that part. `None` if nobody can be in the area.
    around: Option<(Vec3, Vec3)>,
    /// Empty without that part.
    seen: Areas,
}

/// Which space of a map nobody ever sees.
pub struct Unseen {
    leaves: Option<Leaves>,
    /// For each zone, whether anyone can see anything of it.
    is_seen: Vec<bool>,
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
            eyes: vec![Eyes::default()],
        }
    }
}

/// Which places can be reached, as something to compare. It is all that [`Visibility::new`]
/// takes from a map besides its shapes that never move.
pub fn reached(map: &Map) -> Vec<u8> {
    Space::around(map, &places(map)).map_or(Vec::new(), |space| space.reached_bits())
}

impl Visibility {
    /// Takes some seconds at most, whatever the map is like. `see_through` is as
    /// for [`hides`].
    pub fn new(map: &Map, see_through: &[bool]) -> Self {
        Self::find(map, see_through).0
    }

    /// Also finds what nobody ever sees.
    pub fn find(map: &Map, see_through: &[bool]) -> (Self, Unseen) {
        let bounds = map.brushes.iter().map(Brush::bounds);
        let bounds = bounds.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (min, max) = bounds.unwrap_or_default();
        let mut visibility = Self {
            min,
            max,
            ..Self::default()
        };
        let mut unseen = Unseen {
            leaves: None,
            is_seen: Vec::new(),
        };
        let Some(space) = Space::around(map, &places(map)) else {
            tracing::warn!("the map is too crowded to find what is hidden, so all of it is drawn");
            return (visibility, unseen);
        };
        let (occluders, others): (Vec<&Brush>, Vec<&Brush>) =
            (map.brushes.iter()).partition(|brush| hides(brush, see_through));
        let bounds = (min.as_dvec3(), max.as_dvec3());
        let split = split::split(bounds, &occluders, &others, &space);
        let mut leaves = Leaves::new(map, see_through, bounds, &split.nodes, split.areas);
        let Some(openings) = leaves.connect(map, &places(map), &space, MAX_AREAS) else {
            tracing::warn!("the map is too crowded to find what is hidden, so all of it is drawn");
            return (visibility, unseen);
        };
        let zones = &leaves.kinds;
        let seen = flow::visible(&openings, zones);
        let of_zones = |list: &Areas| -> Areas {
            let zones = zones.iter().enumerate().filter(|(zone, _)| list.has(*zone));
            zones.map(|(_, zone)| zone.area).collect()
        };
        visibility.visible = (0..split.areas)
            .map(|area| [area].into_iter().collect())
            .collect();
        visibility.eyes = vec![Eyes::default(); split.areas];
        let mut all = Areas::default();
        for (i, zone) in zones.iter().enumerate() {
            let visible = &mut visibility.visible[zone.area];
            *visible = visible.or(&of_zones(&seen.from_all[i]));
            let Zone {
                eyes: Some(eyes), ..
            } = zone
            else {
                continue;
            };
            all = all.or(&seen.from_eyes[i]);
            let here = &mut visibility.eyes[zone.area];
            here.seen = here.seen.or(&of_zones(&seen.from_eyes[i]));
            let (low, high) = (eyes.0.as_vec3() - NEAR, eyes.1.as_vec3() + NEAR);
            let around = here.around.get_or_insert((low, high));
            *around = (around.0.min(low), around.1.max(high));
        }
        visibility.nodes = split.nodes;
        visibility.closed = split.closed;
        tracing::info!(
            areas = split.areas,
            zones = zones.len(),
            openings = openings.len() / 2,
            "found what is visible from where"
        );
        if all != Areas::default() {
            unseen.is_seen = (0..zones.len()).map(|zone| all.has(zone)).collect();
            unseen.leaves = Some(leaves);
        }
        (visibility, unseen)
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

    /// The areas of which anything may be visible from an eye. `None` for all of them, if it
    /// is where nobody can be: outside of the map, or above an open yard.
    pub fn seen(&self, eye: Vec3) -> Option<&Areas> {
        let Eyes { around, seen } = &self.eyes[self.area(eye)?];
        let (min, max) = (*around)?;
        (eye.cmpge(min).all() && eye.cmple(max).all()).then_some(seen)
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
        let Some(seen) = self.seen(eye) else {
            return true;
        };
        if !(min.cmpge(self.min).all() && max.cmple(self.max).all()) {
            return true;
        }
        self.touches(min, max, |area| seen.has(area))
    }

    /// The areas of which anything may be visible from an eye, or from where it can get in
    /// a box around it on a straight line. That is all of them if the eye is or can get
    /// where nobody can be.
    pub fn seen_around(&self, eye: Vec3, min: Vec3, max: Vec3) -> Areas {
        let from = self.seen(eye).filter(|_| self.keeps_in(min, max));
        let Some(from) = from else {
            return (0..self.areas()).collect();
        };
        let mut seen = *from;
        self.touches(min, max, |area| {
            if from.has(area) {
                seen = seen.or(&self.eyes[area].seen);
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

/// Places where someone or something is. Whatever is connected to one of them counts as
/// space where eyes and lights can be.
fn places(map: &Map) -> Vec<DVec3> {
    let middle = |(min, max): (Vec3, Vec3)| (min + max) / 2.0;
    let lights = map.lights.iter().map(|light| light.position);
    let models = map.models.iter().map(|model| model.position);
    let volumes = map
        .volumes
        .iter()
        .map(|volume| middle((volume.min, volume.max)));
    let movers = map.movers.iter().flat_map(|mover| &mover.brushes);
    let movers = movers.map(|brush| middle(brush.bounds()));
    let others = lights.chain(models).chain(volumes).chain(movers);
    let others = others.map(|place| place.as_dvec3());
    space::starts(map).into_iter().chain(others).collect()
}

impl Unseen {
    /// Whether nobody can ever see the front of a flat convex shape, from anywhere that
    /// players can get to. `visibility` is what `find` returned with this.
    pub fn hides(&self, visibility: &Visibility, corners: &[Vec3], normal: Vec3) -> bool {
        let Some(leaves) = &self.leaves else {
            return false;
        };
        let areas = visibility.areas_of(corners);
        let corners: Vec<DVec3> = corners.iter().map(|corner| corner.as_dvec3()).collect();
        let normal = normal.as_dvec3();
        let mut areas = (0..visibility.areas()).filter(|&area| areas.has(area));
        !areas.any(|area| leaves.borders(area, &corners, normal, |zone| self.is_seen[zone]))
    }

    /// Whether someone can be at a place, as far as walls decide that.
    pub fn is_inside(&self, visibility: &Visibility, place: Vec3) -> bool {
        let Some(leaves) = &self.leaves else {
            return true;
        };
        let area = visibility.area(place);
        let zone = area.and_then(|area| leaves.zone(area, place.as_dvec3()));
        zone.is_some_and(|zone| leaves.kinds[zone].eyes.is_some())
    }
}
