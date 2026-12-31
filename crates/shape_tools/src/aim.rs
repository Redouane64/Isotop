// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the pointer is on in the map.

use editor_api::{At, Mouse, Thing, VisibleMarks, marks};
use glam::{Vec3, Vec4};
use map_api::{Brush, Face, MAX_COORDINATE, Map, Paint, Volume, under_water};
use std::collections::HashSet;

/// Of shapes that only a tool needs.
pub const NO_PAINT: Paint = Paint {
    texture: 0,
    u: Vec4::ZERO,
    v: Vec4::ZERO,
};

/// All shapes that never move, and then those of entities.
pub fn brushes(map: &Map) -> impl Iterator<Item = &Brush> {
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    map.brushes.iter().chain(moving)
}

/// A flat surface that the mouse moves on, across one axis.
#[derive(Clone, Copy)]
pub struct Surface {
    pub axis: usize,
    /// Where it is on that axis.
    pub height: f32,
}

impl Surface {
    /// None if the pointer is not on it, such as in the sky.
    pub fn point(self, at: At) -> Option<Vec3> {
        let mut point = match at {
            At::Flat { point, .. } => point,
            At::Ray { from, direction } => {
                let distance = (self.height - from[self.axis]) / direction[self.axis];
                let point = from + direction * distance;
                let is_near = point.abs().max_element() <= MAX_COORDINATE;
                (distance > 0.0 && is_near).then_some(point)?
            }
        };
        point[self.axis] = self.height;
        Some(point)
    }
}

/// A shape under the pointer.
pub struct Hit {
    /// Where it is in the file.
    pub line: usize,
    /// From the eye. Means nothing in a 2D view.
    pub distance: f32,
    pub point: Vec3,
    /// Where it is on the shape.
    pub face: Face,
    /// How large it looks in a 2D view. In 3D, what is larger comes later.
    size: f32,
}

impl Hit {
    /// The surface that is most like the side of the shape.
    pub fn surface(&self) -> Surface {
        let axis = self.face.plane.normal.abs().max_position();
        let height = self.point[axis];
        Surface { axis, height }
    }
}

/// A shape or a mark under the pointer.
pub struct Target {
    /// Where it is in the file.
    pub line: usize,
    /// From the eye. Means nothing in a 2D view.
    pub distance: f32,
    /// What it moves on in the 3D view.
    pub surface: Surface,
}

/// Everything that can be selected under the pointer. The marks come first, and then
/// the outlines of areas and ladders, because both are drawn in front of all shapes.
pub fn targets(map: &Map, mouse: &Mouse, visible: &dyn VisibleMarks) -> Vec<Target> {
    let mut near = Vec::new();
    let mut all: Vec<Hit> = shapes(map, mouse).chain(waters(map, mouse)).collect();
    for mark in marks(map) {
        let Some(line) = mark.line else {
            continue;
        };
        let middle = mark.middle();
        let mut found = aimed_at(mouse, line, middle).map(|(off, target)| (false, off, target));
        if found.is_none() && mark.has_size() {
            let edges = box_edges(mark.bounds);
            let edges = edges.filter_map(|edge| aimed_at(mouse, line, closest(edge, mouse.at)));
            let edge = edges.min_by(|a, b| a.0.total_cmp(&b.0));
            found = edge.map(|(off, target)| (true, off, target));
        }
        // The 2D views always show them.
        let is_seen = || matches!(mouse.at, At::Flat { .. }) || visible.shows(&mark);
        near.extend(found.filter(|_| is_seen()));
        if let Thing::Ladder(i) = mark.thing
            && is_seen()
        {
            all.extend(ladder(&map.volumes[i], mouse));
        }
    }
    near.sort_by(|a, b| (a.0.cmp(&b.0)).then(a.1.total_cmp(&b.1)));
    let all = in_order(all).into_iter().map(|hit| Target {
        line: hit.line,
        distance: hit.distance,
        surface: hit.surface(),
    });
    let near = near.into_iter().map(|(.., target)| target);
    // A ladder can be there twice.
    let mut lines = HashSet::new();
    let targets = near.chain(all);
    targets.filter(|target| lines.insert(target.line)).collect()
}

/// A place on the mark of a line, and how far the pointer is from it. None if that is
/// out of reach.
pub fn aimed_at(mouse: &Mouse, line: usize, at: Vec3) -> Option<(f32, Target)> {
    let (off, distance, axis) = match mouse.at {
        At::Flat { point, along } => {
            let mut way = at - point;
            way[along] = 0.0;
            (way.length(), 0.0, along)
        }
        At::Ray { from, direction } => {
            let distance = (at - from).dot(direction);
            if distance <= 0.0 {
                return None;
            }
            let off = at.distance(from + direction * distance) / distance;
            // Along the ground, unless that is hard to aim at.
            let axis = match direction.z.abs() > 0.25 {
                true => 2,
                false => direction.abs().max_position(),
            };
            (off, distance, axis)
        }
    };
    let height = at[axis];
    let target = Target {
        line,
        distance,
        surface: Surface { axis, height },
    };
    (off <= mouse.reach).then_some((off, target))
}

/// How far the mouse went, to compare it with `Mouse::reach`.
pub fn way(from: At, to: At) -> f32 {
    match (from, to) {
        (At::Ray { direction: a, .. }, At::Ray { direction: b, .. }) => a.distance(b),
        (At::Flat { point: a, .. }, At::Flat { point: b, .. }) => a.distance(b),
        // It never goes from one view to another.
        _ => 0.0,
    }
}

/// The point of an edge that is closest to where the mouse points.
pub fn closest([a, b]: [Vec3; 2], at: At) -> Vec3 {
    let (start, direction) = match at {
        At::Flat { point, along } => (point, Vec3::AXES[along]),
        At::Ray { from, direction } => (from, direction),
    };
    // Without what is along the direction.
    let across = |v: Vec3| v - direction * v.dot(direction);
    let (way, off) = (across(b - a), across(start - a));
    let share = way.dot(off) / way.length_squared().max(1e-6);
    a + (b - a) * share.clamp(0.0, 1.0)
}

/// A 2D view along an axis looks from above, from the right or from the front, which is
/// towards -Y.
pub fn towards_viewer(along: usize) -> Vec3 {
    match along {
        1 => Vec3::NEG_Y,
        _ => Vec3::AXES[along],
    }
}

/// Every shape under the pointer: in 3D the nearest first, and in 2D the smallest.
pub fn hits(map: &Map, mouse: &Mouse) -> Vec<Hit> {
    in_order(shapes(map, mouse).collect())
}

/// The same with water.
pub fn hits_with_water(map: &Map, mouse: &Mouse) -> Vec<Hit> {
    in_order(shapes(map, mouse).chain(waters(map, mouse)).collect())
}

fn shapes(map: &Map, mouse: &Mouse) -> impl Iterator<Item = Hit> {
    brushes(map).filter_map(|brush| hit(brush, brush.line?, mouse))
}

/// The 3D view shows only the surface of water, from both sides, and not where other
/// water goes on above it.
fn waters(map: &Map, mouse: &Mouse) -> impl Iterator<Item = Hit> {
    map.volumes.iter().filter_map(|volume| {
        let (line, shape) = (volume.line?, volume.water()?);
        let At::Ray { from, .. } = mouse.at else {
            return hit(&shape, line, mouse);
        };
        let face = shape.faces().iter().find(|f| f.plane.normal.z > 0.5)?;
        let (axis, height) = (2, volume.max.z);
        let point = Surface { axis, height }.point(mouse.at)?;
        let is_inside = point.clamp(volume.min, volume.max) == point;
        let is_seen = is_inside && under_water(&map.volumes, point).is_none();
        is_seen.then(|| Hit {
            line,
            distance: from.distance(point),
            point,
            face: face.clone(),
            size: 0.0,
        })
    })
}

/// The space of a ladder, which nothing shows but its mark. So in 3D it comes after
/// everything else.
fn ladder(volume: &Volume, mouse: &Mouse) -> Option<Hit> {
    let hit = hit(&volume.shape(NO_PAINT)?, volume.line?, mouse)?;
    let size = match mouse.at {
        At::Flat { .. } => hit.size,
        At::Ray { .. } => f32::INFINITY,
    };
    Some(Hit { size, ..hit })
}

fn hit(brush: &Brush, line: usize, mouse: &Mouse) -> Option<Hit> {
    let (from, direction, reach) = match mouse.at {
        At::Ray { from, direction } => (from, direction, 0.0),
        At::Flat { point, along } => {
            let out = towards_viewer(along);
            (point + out * 2.0 * MAX_COORDINATE, -out, mouse.reach)
        }
    };
    let (distance, face) = meet(brush, from, direction, reach)?;
    let (min, max) = brush.bounds();
    let size = match mouse.at {
        At::Flat { along, .. } => {
            let mut size = max - min;
            size[along] = 1.0;
            size.element_product()
        }
        At::Ray { .. } => 0.0,
    };
    Some(Hit {
        line,
        distance,
        point: from + direction * distance,
        face: face.clone(),
        size,
    })
}

fn in_order(mut hits: Vec<Hit>) -> Vec<Hit> {
    hits.sort_by(|a, b| (a.size.total_cmp(&b.size)).then(a.distance.total_cmp(&b.distance)));
    // One line can make several.
    let mut lines = Vec::new();
    hits.retain(|hit| {
        let is_new = !lines.contains(&hit.line);
        lines.push(hit.line);
        is_new
    });
    hits
}

/// How far away a ray enters a shape that is larger by `reach` on every side, and
/// the face there.
fn meet(brush: &Brush, from: Vec3, direction: Vec3, reach: f32) -> Option<(f32, &Face)> {
    let (mut enter, mut leave) = (0.0, f32::INFINITY);
    let mut entered = None;
    for face in brush.faces() {
        let plane = face.plane;
        let outside = plane.normal.dot(from) - plane.distance - reach;
        let speed = plane.normal.dot(direction);
        if speed.abs() < 1e-6 {
            if outside > 0.0 {
                return None;
            }
        } else if speed > 0.0 {
            leave = f32::min(leave, -outside / speed);
        } else if -outside / speed > enter {
            enter = -outside / speed;
            entered = Some(face);
        }
    }
    entered.filter(|_| enter <= leave).map(|face| (enter, face))
}

/// The edges of a shape, once each.
pub fn edges(brush: &Brush) -> impl Iterator<Item = [Vec3; 2]> {
    let all = brush.faces().iter().flat_map(face_edges);
    // Each belongs to two faces, once in each direction.
    all.filter(|[a, b]| a.to_array() < b.to_array())
}

/// The edges of a face, all the way around.
pub fn face_edges(face: &Face) -> impl Iterator<Item = [Vec3; 2]> {
    let corners = face.corners();
    let next = corners.iter().cycle().skip(1);
    corners.iter().zip(next).map(|(&a, &b)| [a, b])
}

/// The same as `edges`, of a box.
pub fn box_edges((min, max): (Vec3, Vec3)) -> impl Iterator<Item = [Vec3; 2]> {
    (0..12).map(move |i| {
        let axis = i / 4;
        let mut start = min;
        for (side, other) in [(axis + 1) % 3, (axis + 2) % 3].into_iter().enumerate() {
            if i >> side & 1 == 1 {
                start[other] = max[other];
            }
        }
        let mut end = start;
        end[axis] = max[axis];
        [start, end]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_api::Action;

    #[test]
    fn a_2d_view_shows_the_side_that_faces_it() {
        let map = "isotope-map 1\nspawn at 0 0 0\nbox min 0 0 0 max 2 2 2 texture a";
        let map = map_text::parse(map.as_bytes()).unwrap();
        // With X or Y to the right and Z or Y up, from the right, the front and above.
        for (along, side) in [(0, "+x"), (1, "-y"), (2, "+z")] {
            let mut point = Vec3::ONE;
            point[along] = 0.0;
            let mouse = Mouse {
                action: Action::Move,
                at: At::Flat { point, along },
                reach: 0.1,
                has_shift: false,
            };
            assert_eq!(hits(&map, &mouse)[0].face.side.as_deref(), Some(side));
        }
    }
}
