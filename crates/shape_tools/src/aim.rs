// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the pointer is on in the map.

use editor_api::{At, Mouse, Thing, VisibleMarks, marks, towards_viewer};
use glam::{Vec3, Vec4};
use map_api::{Brush, Face, MAX_COORDINATE, Map, Paint, PlacedModel, Volume, under_water};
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

/// A shape or a model under the pointer.
pub struct Hit {
    /// Where it is in the file.
    pub line: usize,
    /// From the eye. Means nothing in a 2D view.
    pub distance: f32,
    pub point: Vec3,
    /// Where the surface looks there.
    pub normal: Vec3,
    /// Where it is on the shape. None for a model, which has no sides.
    pub face: Option<Face>,
    /// How large it looks in a 2D view. In 3D, what is larger comes later.
    size: f32,
}

impl Hit {
    /// The surface that is most like the side of the shape.
    pub fn surface(&self) -> Surface {
        let axis = self.normal.abs().max_position();
        let height = self.point[axis];
        Surface { axis, height }
    }

    /// What it moves on. Nobody sees which side of a model is flat, so it goes along the
    /// ground like a mark.
    fn way(&self, at: At) -> Surface {
        let axis = match at {
            At::Ray { direction, .. } if self.face.is_none() => ground(direction),
            _ => return self.surface(),
        };
        let height = self.point[axis];
        Surface { axis, height }
    }
}

/// Something in the map or its mark under the pointer.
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
    let all = shapes(map, mouse).chain(models(map, mouse));
    let mut all: Vec<Hit> = all.chain(waters(map, mouse)).collect();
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
        surface: hit.way(mouse.at),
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
            (off, distance, ground(direction))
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

/// The axis across which something moves: along the ground, unless that is hard to aim at.
fn ground(direction: Vec3) -> usize {
    match direction.z.abs() > 0.25 {
        true => 2,
        false => direction.abs().max_position(),
    }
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

/// Every shape under the pointer: in 3D the nearest first, and in 2D the smallest.
pub fn hits(map: &Map, mouse: &Mouse) -> Vec<Hit> {
    in_order(shapes(map, mouse).collect())
}

/// The same with water.
pub fn hits_with_water(map: &Map, mouse: &Mouse) -> Vec<Hit> {
    in_order(shapes(map, mouse).chain(waters(map, mouse)).collect())
}

/// The same with water and models.
pub fn hits_with_everything(map: &Map, mouse: &Mouse) -> Vec<Hit> {
    let all = shapes(map, mouse).chain(waters(map, mouse));
    in_order(all.chain(models(map, mouse)).collect())
}

/// Shapes and models.
pub fn hits_with_models(map: &Map, mouse: &Mouse) -> Vec<Hit> {
    in_order(shapes(map, mouse).chain(models(map, mouse)).collect())
}

/// In 3D what people see of them, and in 2D their outlines. One without a file has only
/// a mark.
fn models(map: &Map, mouse: &Mouse) -> impl Iterator<Item = Hit> {
    let hit = |model: &PlacedModel| {
        let line = model.line?;
        let At::Ray { from, direction } = mouse.at else {
            let hit = hit(&*model.outline()?, line, mouse)?;
            return Some(Hit { face: None, ..hit });
        };
        let far = 4.0 * MAX_COORDINATE;
        let (share, normal) = model.hit(from, direction * far)?;
        let distance = far * share;
        Some(Hit {
            line,
            distance,
            point: from + direction * distance,
            normal,
            face: None,
            size: 0.0,
        })
    };
    map.models.iter().filter_map(hit)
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
            normal: face.plane.normal,
            face: Some(face.clone()),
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
        normal: face.plane.normal,
        face: Some(face.clone()),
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
pub mod tests {
    use super::*;
    use editor_api::Action;
    use map_api::{ModelShape, Reach};
    use std::sync::Arc;

    /// Gives every model called `table` its shape: a top of 2 x 2 m, 1 m above the floor,
    /// and nothing below it.
    pub fn with_tables(mut map: Map) -> Map {
        let corner = |x: f32, y: f32| Vec3::new(x, y, 1.0);
        let [a, b, c, d] = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        let shape = ModelShape {
            min: Vec3::new(-1.0, -1.0, 0.0),
            max: c,
            opaque: vec![[a, b, c], [a, c, d]],
        };
        let shape = Arc::new(shape);
        let reach = Reach::of(shape.corners()).unwrap();
        for model in map.models.iter_mut().filter(|model| model.name == "table") {
            model.shape = Some(shape.clone());
            model.brushes = reach.place(model).into_iter().collect();
        }
        map
    }

    #[test]
    fn a_model_is_hit_where_people_see_it() {
        let map = "isotope-map 1\nspawn at 9 9 0\n\
            box min -9 5 -9 max 9 6 9 texture a\n\
            model table at 0 0 0\nmodel table at 0 3 0 solid none\nmodel lost at 4 0 0\n\
            entity door name gate\nmodel table at -4 0 0 entity gate";
        let map = with_tables(map_text::parse(map.as_bytes()).unwrap());
        let lines = |at| {
            let mouse = Mouse {
                action: Action::Press,
                at,
                reach: 0.05,
                has_shift: false,
            };
            let found = targets(&map, &mouse, &());
            found.iter().map(|target| target.line).collect::<Vec<_>>()
        };
        let ray = |from: [f32; 3], to: [f32; 3]| {
            let (from, to) = (Vec3::from(from), Vec3::from(to));
            let direction = (to - from).normalize();
            At::Ray { from, direction }
        };
        // Down on one table, and then through the space below the other.
        assert_eq!(lines(ray([0.0, -4.0, 3.0], [0.0, 0.0, 1.0])), [4, 3]);
        assert_eq!(lines(ray([0.0, -4.0, 1.5], [0.0, 3.0, 1.0])), [5, 3]);
        assert_eq!(lines(ray([0.0, -4.0, 0.5], [0.0, 3.0, 0.5])), [3]);
        // One without a file has a mark, and that of an entity its own line.
        assert_eq!(lines(ray([4.0, -4.0, 1.0], [4.0, 0.0, 0.0])), [6, 3]);
        assert_eq!(lines(ray([-4.0, -4.0, 3.0], [-4.0, 0.0, 1.0])), [8, 3]);
        // In a 2D view, all of its outline counts.
        let front = |x, z| At::Flat {
            point: Vec3::new(x, 0.0, z),
            along: 1,
        };
        assert_eq!(lines(front(0.5, 0.5)), [4, 5, 3]);
        assert_eq!(lines(front(1.03, 0.5)), [4, 5, 3], "close to it");
        assert_eq!(lines(front(1.2, 0.5)), [3]);
        assert_eq!(lines(front(4.0, 0.0)), [6, 3]);
    }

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
            let face = hits(&map, &mouse).remove(0).face.unwrap();
            assert_eq!(face.side.as_deref(), Some(side));
        }
    }
}
