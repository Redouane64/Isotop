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

/// How large the boxes are that views are found for, in metres. Larger ones would show what
/// only others see, who stand somewhere else in the same yard.
const BOX: f32 = 4.0;
/// How many of them a map can have. With more, all are larger.
const MAX_BOXES: usize = 4096;
/// In maps with more places in the properties of entities, nothing counts as unseen.
const MAX_VIEWPOINTS: usize = 2000;

/// The visible parts of a map. It needs at most about 700 kB, and mostly a few.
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
#[derive(Clone, Debug, Default)]
struct Eyes {
    /// The box around that part. Without size if nobody can be in the area.
    min: Vec3,
    max: Vec3,
    /// How many smaller boxes of the same size that one is divided into, along x, y and z.
    counts: [usize; 3],
    /// What can be seen from each of them, row by row along x, and layer by layer. Empty if
    /// nobody can be in the area.
    seen: Vec<Areas>,
}

impl Eyes {
    /// The box that a place is in, along each axis. The closest one from outside.
    fn place(&self, place: Vec3) -> [usize; 3] {
        let size = (self.max - self.min).max(Vec3::splat(NEAR));
        let at = ((place - self.min) / size).to_array();
        [0, 1, 2].map(|axis| {
            let count = self.counts[axis];
            ((at[axis] * count as f32) as usize).min(count.max(1) - 1)
        })
    }

    fn index(&self, [x, y, z]: [usize; 3]) -> usize {
        (z * self.counts[1] + y) * self.counts[0] + x
    }

    fn has(&self, place: Vec3) -> bool {
        let is_in = place.cmpge(self.min).all() && place.cmple(self.max).all();
        is_in && !self.seen.is_empty()
    }

    /// From anywhere in a box.
    fn seen_from(&self, min: Vec3, max: Vec3) -> Areas {
        let mut seen = Areas::default();
        let apart = min.cmpgt(self.max).any() || max.cmplt(self.min).any();
        if apart || self.seen.is_empty() {
            return seen;
        }
        let (low, high) = (self.place(min), self.place(max));
        for z in low[2]..=high[2] {
            for y in low[1]..=high[1] {
                for x in low[0]..=high[0] {
                    seen = seen.or(&self.seen[self.index([x, y, z])]);
                }
            }
        }
        seen
    }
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
/// map's textures whether anything behind it can be seen. A shape that is never drawn
/// hides nothing.
pub fn hides(brush: &Brush, see_through: &[bool]) -> bool {
    let is_see_through = |face: &Face| see_through.get(face.paint.texture) == Some(&true);
    !brush.unseen && !brush.faces().iter().any(is_see_through)
}

/// The shapes of a map that never move and are drawn. For what can be seen from where,
/// the others are not there at all: eyes look through them, and a room that only they
/// close is still open.
pub(crate) fn drawn(map: &Map) -> impl Iterator<Item = &Brush> {
    map.brushes.iter().filter(|brush| !brush.unseen)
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

/// Which places can be reached and seen from, as something to compare. It is all that
/// [`Visibility::find`] takes from a map besides its shapes that never move.
pub fn reached(map: &Map) -> Vec<u8> {
    let Some(space) = Space::around(map, &places(map)) else {
        return Vec::new();
    };
    let mut reached = space.reached_bits();
    // The others are in a room, where they change nothing.
    let mut outside = viewpoints(map);
    outside.retain(|&point| space.is_in_grid(point) && !space.surrounds(point));
    outside.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).expect("finite"));
    outside.dedup();
    let numbers = outside.iter().flat_map(|point| point.to_array());
    reached.extend(numbers.flat_map(f64::to_le_bytes));
    reached
}

impl Visibility {
    /// Takes some seconds at most, whatever the map is like. `see_through` is as
    /// for [`hides`].
    pub fn new(map: &Map, see_through: &[bool]) -> Self {
        Self::find(map, see_through).0
    }

    /// Also finds what nobody ever sees.
    pub fn find(map: &Map, see_through: &[bool]) -> (Self, Unseen) {
        let bounds = drawn(map).map(Brush::bounds);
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
            drawn(map).partition(|brush| hides(brush, see_through));
        let bounds = (min.as_dvec3(), max.as_dvec3());
        let split = split::split(bounds, &occluders, &others, &space);
        let mut leaves = Leaves::new(map, see_through, bounds, &split.nodes, split.areas);
        let Some(openings) = leaves.connect(map, &places(map), &space, MAX_AREAS) else {
            tracing::warn!("the map is too crowded to find what is hidden, so all of it is drawn");
            return (visibility, unseen);
        };
        visibility.nodes = split.nodes;
        let zones = &leaves.kinds;
        let mut eyes = boxes(zones, split.areas);
        let mut places = Vec::new();
        let mut boxes = Vec::new();
        for (area, eyes) in eyes.iter().enumerate() {
            for (i, (low, high)) in small_boxes(eyes).enumerate() {
                for zone in leaves.zones_in(area, (low, high)) {
                    places.push((area, i));
                    boxes.push((zone, (low, high)));
                }
            }
        }
        // Nobody walks around at these, so they only decide what is never seen.
        let viewpoints = viewpoints(map);
        let has_all = viewpoints.len() <= MAX_VIEWPOINTS;
        for point in viewpoints.into_iter().take(MAX_VIEWPOINTS) {
            let area = visibility.area(point.as_vec3());
            let zone = area.and_then(|area| leaves.zone(area, point));
            let zone = zone.filter(|&zone| zones[zone].eyes.is_none());
            boxes.extend(
                zone.map(|zone| (zone, (point - f64::from(NEAR), point + f64::from(NEAR)))),
            );
        }
        let seen = flow::visible(&openings, zones, &boxes);
        let of_zones = |list: &Areas| -> Areas {
            let zones = zones.iter().enumerate().filter(|(zone, _)| list.has(*zone));
            zones.map(|(_, zone)| zone.area).collect()
        };
        visibility.visible = (0..split.areas)
            .map(|area| Areas::from_iter([area]))
            .collect();
        for (zone, from_all) in zones.iter().zip(&seen.from_all) {
            let visible = &mut visibility.visible[zone.area];
            *visible = visible.or(&of_zones(from_all));
        }
        let all = seen.from_boxes.iter();
        let all = all.fold(Areas::default(), |all, seen| all.or(seen));
        for ((area, i), seen) in places.into_iter().zip(&seen.from_boxes) {
            let row = &mut eyes[area].seen[i];
            *row = row.or(&of_zones(seen));
        }
        // Rounding may put an eye into a box that no free space is in.
        for eyes in &mut eyes {
            let any = eyes
                .seen
                .iter()
                .fold(Areas::default(), |any, row| any.or(row));
            let empty = eyes.seen.iter_mut().filter(|row| **row == Areas::default());
            empty.for_each(|row| *row = any);
        }
        visibility.eyes = eyes;
        visibility.closed = split.closed;
        tracing::info!(
            areas = split.areas,
            zones = zones.len(),
            boxes = visibility
                .eyes
                .iter()
                .map(|eyes| eyes.seen.len())
                .sum::<usize>(),
            openings = openings.len() / 2,
            "found what is visible from where"
        );
        if all != Areas::default() && has_all {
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
        let eyes = &self.eyes[self.area(eye)?];
        eyes.has(eye)
            .then(|| &eyes.seen[eyes.index(eyes.place(eye))])
    }

    /// The places from where anything of some areas may be visible, one bit for each. They
    /// only tell how much is seen from the same places.
    pub fn watchers(&self, areas: &Areas) -> Vec<u64> {
        let rows: Vec<&Areas> = self.eyes.iter().flat_map(|eyes| &eyes.seen).collect();
        let word = |rows: &[&Areas]| {
            let bits = rows.iter().enumerate();
            bits.fold(0, |word, (i, row)| {
                word | u64::from(row.overlaps(areas)) << i
            })
        };
        rows.chunks(64).map(word).collect()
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
                seen = seen.or(&self.eyes[area].seen_from(min, max));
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

/// For each area the box around its zones with eyes, and how it is divided.
fn boxes(zones: &[Zone], areas: usize) -> Vec<Eyes> {
    let mut eyes = vec![Eyes::default(); areas];
    for zone in zones {
        let Some((min, max)) = zone.eyes else {
            continue;
        };
        let (min, max) = (min.as_vec3() - NEAR, max.as_vec3() + NEAR);
        let eyes = &mut eyes[zone.area];
        let is_first = eyes.min == eyes.max;
        eyes.min = if is_first { min } else { eyes.min.min(min) };
        eyes.max = if is_first { max } else { eyes.max.max(max) };
    }
    let mut size = BOX;
    loop {
        for eyes in &mut eyes {
            let counts = ((eyes.max - eyes.min) / size).ceil();
            eyes.counts = counts.to_array().map(|count| count as usize);
        }
        let count = |eyes: &Eyes| eyes.counts.iter().product::<usize>();
        if eyes.iter().map(count).sum::<usize>() <= MAX_BOXES.max(areas) {
            break;
        }
        size *= 1.2;
    }
    for eyes in &mut eyes {
        eyes.seen = vec![Areas::default(); eyes.counts.iter().product()];
    }
    eyes
}

/// The boxes that one is divided into, in the order of `Eyes::seen`.
fn small_boxes(eyes: &Eyes) -> impl Iterator<Item = (DVec3, DVec3)> {
    let Eyes {
        min, max, counts, ..
    } = eyes;
    let size = (max - min) / Vec3::from_array(counts.map(|count| count.max(1) as f32));
    (0..eyes.seen.len()).map(move |i| {
        let at = [
            i % counts[0],
            i / counts[0] % counts[1],
            i / counts[0] / counts[1],
        ];
        let low = min + size * Vec3::from_array(at.map(|n| n as f32));
        ((low - NEAR).as_dvec3(), (low + size + NEAR).as_dvec3())
    })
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

/// Single points from where a script may let players look, also outside of all rooms. What a
/// property means is up to the game, so this is every one that could be a place.
fn viewpoints(map: &Map) -> Vec<DVec3> {
    let properties = map.entities.iter().flat_map(|entity| &entity.properties);
    properties.filter_map(|(_, value)| point(value)).collect()
}

/// A text that is nothing but three numbers.
fn point(text: &str) -> Option<DVec3> {
    let numbers = text.split_whitespace().map(|word| word.parse().ok());
    let numbers: Vec<f64> = numbers.take(4).collect::<Option<_>>()?;
    let point = DVec3::from(<[f64; 3]>::try_from(numbers).ok()?);
    point.is_finite().then_some(point)
}

impl Unseen {
    /// Whether nobody can ever see the front of a flat convex shape, from anywhere that
    /// players can get to. `visibility` is what `find` returned with this.
    pub fn hides(&self, visibility: &Visibility, corners: &[Vec3], normal: Vec3) -> bool {
        let Some(leaves) = &self.leaves else {
            return false;
        };
        let lifted: Vec<Vec3> = corners
            .iter()
            .map(|&corner| corner + normal * leaves::LIFT as f32)
            .collect();
        let areas = visibility
            .areas_of(corners)
            .or(&visibility.areas_of(&lifted));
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
