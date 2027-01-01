// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A map seen from one side, as lines on a flat surface in metres. X is right
//! and Y is up on it.

use super::look::Bounds;
use editor_api::{Kind, Thing, path_lines};
use glam::{Vec2, Vec3};
use map_api::{Brush, MAX_COORDINATE, Map, VolumeKind};
use world::EntityTypes;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Above,
    Front,
    Right,
}

impl Side {
    pub const ALL: [Self; 3] = [Self::Above, Self::Front, Self::Right];

    pub fn flat(self, p: Vec3) -> Vec2 {
        match self {
            Self::Above => Vec2::new(p.x, p.y),
            Self::Front => Vec2::new(p.x, p.z),
            Self::Right => Vec2::new(p.y, p.z),
        }
    }

    /// The axis that it looks along.
    pub fn along(self) -> usize {
        match self {
            Self::Above => 2,
            Self::Front => 1,
            Self::Right => 0,
        }
    }

    /// The opposite of `flat`, with 0 on the axis that it looks along.
    pub fn deep(self, p: Vec2) -> Vec3 {
        match self {
            Self::Above => Vec3::new(p.x, p.y, 0.0),
            Self::Front => Vec3::new(p.x, 0.0, p.y),
            Self::Right => Vec3::new(0.0, p.x, p.y),
        }
    }
}

pub type Line = [Vec2; 2];

/// The outline of one shape.
pub struct Shape {
    /// Index into `Map::entities`, unless it belongs to the world.
    pub entity: Option<usize>,
    pub lines: Vec<Line>,
    pub min: Vec2,
    pub max: Vec2,
}

impl Shape {
    fn new(side: Side, entity: Option<usize>, brush: &Brush) -> Self {
        let mut lines = Vec::new();
        for face in brush.faces() {
            let corners = face.corners();
            let next = corners.iter().cycle().skip(1);
            for (&a, &b) in corners.iter().zip(next) {
                // Without the difference between 0 and -0.
                let [a, b] = [a, b].map(|p| side.flat(p) + 0.0);
                match (a.x, a.y).partial_cmp(&(b.x, b.y)) {
                    Some(std::cmp::Ordering::Less) => lines.push([a, b]),
                    Some(std::cmp::Ordering::Greater) => lines.push([b, a]),
                    _ => {}
                }
            }
        }
        // Faces share their edges, and the front of a box hides its back.
        let key = |[a, b]: &Line| [a.x, a.y, b.x, b.y].map(f32::to_bits);
        lines.sort_by_key(key);
        lines.dedup();
        let (min, max) = brush.bounds();
        Self {
            entity,
            lines,
            min: side.flat(min),
            max: side.flat(max),
        }
    }

    /// Only the outermost lines. What players bump into at a model has many sides, and
    /// nobody sees them.
    fn around(side: Side, entity: Option<usize>, brush: &Brush) -> Self {
        let corners = brush.faces().iter().flat_map(|face| face.corners());
        let corners = outline(corners.map(|p| side.flat(*p) + 0.0).collect());
        let next = corners.iter().cycle().skip(1);
        let (min, max) = brush.bounds();
        Self {
            entity,
            lines: corners.iter().zip(next).map(|(&a, &b)| [a, b]).collect(),
            min: side.flat(min),
            max: side.flat(max),
        }
    }

    fn area(side: Side, entity: Option<usize>, (min, max): Bounds) -> Self {
        let (min, max) = (side.flat(min), side.flat(max));
        let corners = [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)];
        Self {
            entity,
            lines: (0..4).map(|i| [corners[i], corners[(i + 1) % 4]]).collect(),
            min,
            max,
        }
    }

    /// Whether a point is inside the outline, or this close to one of its lines.
    fn is_at(&self, p: Vec2, reach: f32) -> bool {
        if p.cmplt(self.min - reach).any() || p.cmpgt(self.max + reach).any() {
            return false;
        }
        // The shape is convex, so it lies between its outermost lines.
        let crossed = self
            .lines
            .iter()
            .filter(|[a, b]| (a.y > p.y) != (b.y > p.y));
        let x = crossed.map(|[a, b]| a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x));
        let (low, high) = x.fold((f32::MAX, f32::MIN), |(low, high), x| {
            (low.min(x), high.max(x))
        });
        let distance = |[a, b]: &Line| {
            let way = *b - *a;
            let along = (p - *a).dot(way) / way.length_squared().max(1e-12);
            p.distance(*a + way * along.clamp(0.0, 1.0))
        };
        (low <= p.x && p.x <= high) || self.lines.iter().any(|line| distance(line) <= reach)
    }
}

/// The corners of the smallest convex shape around some points.
fn outline(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut corners: Vec<Vec2> = Vec::new();
    // Below from left to right, and then above and back.
    let back = points.iter().rev().skip(1);
    let mut first = 1;
    for (i, &p) in points.iter().chain(back).enumerate() {
        if i == points.len() {
            first = corners.len();
        }
        while let [.., a, b] = corners[..]
            && corners.len() > first
            && (b - a).perp_dot(p - b) <= 1e-7
        {
            corners.pop();
        }
        corners.push(p);
    }
    corners.pop();
    corners
}

/// The place of an entity without shapes.
pub struct Mark {
    pub entity: usize,
    pub at: Vec2,
    pub kind: Kind,
}

/// Everything in a map that a view shows.
pub struct Drawing {
    /// Those of entities come last.
    pub shapes: Vec<Shape>,
    /// Ladders and forces.
    pub unseen: [(Kind, Vec<Shape>); 2],
    pub marks: Vec<Mark>,
    pub paths: Vec<Line>,
}

impl Drawing {
    pub fn new(side: Side, map: &Map, types: &EntityTypes) -> Self {
        let (mut shapes, mut ladders, mut forces) = (Vec::new(), Vec::new(), Vec::new());
        for volume in &map.volumes {
            let all = match volume.kind {
                VolumeKind::Water { .. } => &mut shapes,
                VolumeKind::Ladder { .. } => &mut ladders,
                VolumeKind::Force(_) => &mut forces,
            };
            all.push(Shape::area(side, None, (volume.min, volume.max)));
        }
        shapes.extend(map.brushes.iter().map(|b| Shape::new(side, None, b)));
        for mover in &map.movers {
            let new = |brush| Shape::new(side, Some(mover.entity), brush);
            shapes.extend(mover.brushes.iter().map(new));
        }
        for model in &map.models {
            let owner = model.mover.map(|mover| map.movers[mover].entity);
            let outline = model.outline();
            shapes.extend(outline.map(|brush| Shape::around(side, owner, &brush)));
        }
        let paths = map.paths.iter().flat_map(|named| path_lines(&named.path));
        let mut marks = Vec::new();
        for mark in editor_api::marks(map) {
            let Thing::Entity(entity) = mark.thing else {
                continue;
            };
            if mark.has_size() {
                shapes.push(Shape::area(side, Some(entity), mark.bounds));
            }
            let at = side.flat(mark.middle());
            let kind = mark.kind(map, types);
            marks.push(Mark { entity, at, kind });
        }
        Self {
            shapes,
            unseen: [(Kind::Ladder, ladders), (Kind::Force, forces)],
            marks,
            paths: paths.map(|line| line.map(|p| side.flat(p))).collect(),
        }
    }

    /// The entity at a point, the smallest one first. If `selected` is there too,
    /// it is the one after that, so that clicking again reaches all of them.
    pub fn pick(&self, p: Vec2, reach: f32, selected: Option<usize>) -> Option<usize> {
        let marks = self
            .marks
            .iter()
            .filter(|mark| mark.at.distance(p) <= reach);
        let mut found: Vec<_> = marks.map(|mark| (0.0, mark.entity)).collect();
        for shape in &self.shapes {
            if let Some(entity) = shape.entity
                && shape.is_at(p, reach)
            {
                found.push(((shape.max - shape.min).element_product(), entity));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut entities = Vec::new();
        for (_, entity) in found {
            if !entities.contains(&entity) {
                entities.push(entity);
            }
        }
        let last = entities.iter().position(|&entity| Some(entity) == selected);
        let next = last.map_or(0, |i| (i + 1) % entities.len());
        entities.get(next).copied()
    }
}

/// The part of the surface that a view shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub middle: Vec2,
    /// How many points of the screen a metre has.
    pub scale: f32,
    /// Of the view, in points.
    pub size: Vec2,
}

impl Place {
    const MIN_SCALE: f32 = 0.1;
    const MAX_SCALE: f32 = 1000.0;

    /// Shows all of a box, with some space around it.
    pub fn around(min: Vec2, max: Vec2, size: Vec2) -> Self {
        let scale = (size * 0.9 / (max - min).max(Vec2::splat(1.0))).min_element();
        Self {
            middle: (min + max) / 2.0,
            scale: scale.clamp(Self::MIN_SCALE, Self::MAX_SCALE),
            size,
        }
    }

    /// Points from the middle of the view, where Y is down.
    pub fn to_screen(self, p: Vec2) -> Vec2 {
        (p - self.middle) * self.scale * Vec2::new(1.0, -1.0)
    }

    pub fn to_map(self, p: Vec2) -> Vec2 {
        self.middle + p / self.scale * Vec2::new(1.0, -1.0)
    }

    /// What is at `from` on the screen gets to `from + way`.
    pub fn drag(&mut self, way: Vec2) {
        let far = Vec2::splat(MAX_COORDINATE);
        self.middle = self.to_map(-way).clamp(-far, far);
    }

    /// What is at `pointer` on the screen stays there.
    pub fn zoom(&mut self, factor: f32, pointer: Vec2) {
        let there = self.to_map(pointer);
        self.scale = (self.scale * factor).clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        self.drag((there - self.to_map(pointer)) * self.scale * Vec2::new(-1.0, 1.0));
    }

    /// The lowest and the highest point in view.
    pub fn bounds(self) -> (Vec2, Vec2) {
        let half = self.size / 2.0 / self.scale;
        (self.middle - half, self.middle + half)
    }

    pub fn shows(self, min: Vec2, max: Vec2) -> bool {
        let (low, high) = self.bounds();
        max.cmpge(low).all() && min.cmple(high).all()
    }

    /// Moves to a box. Its size on the screen only changes if it fills more than all of
    /// the view, or so little that nobody finds it.
    pub fn look_at(&mut self, min: Vec2, max: Vec2) {
        let part = ((max - min) * self.scale / self.size).max_element();
        if !(0.1..=0.9).contains(&part) {
            // With some of what is around it.
            let room = (max - min).max(Vec2::splat(1.0));
            *self = Self::around(min - room, max + room, self.size);
        }
        self.middle = (min + max) / 2.0;
    }

    /// The part of a line that is in view.
    pub fn cut(self, [a, b]: Line) -> Option<Line> {
        let (low, high) = self.bounds();
        let way = b - a;
        let (mut from, mut to) = (0.0f32, 1.0f32);
        for axis in 0..2 {
            if way[axis] == 0.0 {
                if a[axis] < low[axis] || a[axis] > high[axis] {
                    return None;
                }
                continue;
            }
            let ends = [low, high].map(|end| (end[axis] - a[axis]) / way[axis]);
            from = from.max(ends[0].min(ends[1]));
            to = to.min(ends[0].max(ends[1]));
        }
        (from <= to).then(|| [a + way * from, a + way * to])
    }

    /// Metres between the lines of the grid: 1, 2 or 5 and any number of zeros.
    pub fn grid(self) -> f32 {
        /// In points.
        const CLOSEST: f32 = 10.0;
        let least = CLOSEST / self.scale;
        let ten = 10f32.powf(least.log10().floor());
        let steps = [1.0, 2.0, 5.0].map(|step| step * ten);
        let step = steps.into_iter().find(|step| *step >= least);
        step.unwrap_or(10.0 * ten)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawings(map: &str) -> [Drawing; 3] {
        let map = format!("isotope-map 1\nspawn at 0 0 0\n{map}");
        let map = map_text::parse(map.as_bytes()).unwrap();
        Side::ALL.map(|side| Drawing::new(side, &map, &EntityTypes::default()))
    }

    #[test]
    fn a_shape_becomes_the_outline_of_each_side_without_doubles() {
        let views = drawings("box min 1 2 3 max 5 7 9 texture a");
        let expected = [
            ((1., 2.), (5., 7.)),
            ((1., 3.), (5., 9.)),
            ((2., 3.), (7., 9.)),
        ];
        for (view, (min, max)) in views.iter().zip(expected) {
            let [shape] = &view.shapes[..] else {
                panic!("{} shapes", view.shapes.len());
            };
            assert_eq!((shape.min, shape.max), (min.into(), max.into()));
            assert_eq!(shape.lines.len(), 4);
        }
        // From the front, a wedge that rises to +X is a triangle.
        let views = drawings("wedge min 0 0 0 max 4 2 1 texture a rises +x");
        assert_eq!(views.map(|view| view.shapes[0].lines.len()), [4, 3, 4]);
    }

    #[test]
    fn looking_at_something_shows_it_in_the_middle_and_large_enough() {
        let size = Vec2::new(500.0, 300.0);
        let start = Place::around(Vec2::splat(-50.0), Vec2::splat(50.0), size);
        let looking = |min: Vec2, max: Vec2| {
            let mut place = start;
            place.look_at(min, max);
            assert_eq!(place.middle, (min + max) / 2.0);
            let part = ((max - min) * place.scale / size).max_element();
            assert!((0.05..=0.95).contains(&part), "{part}");
            place.scale == start.scale
        };
        let corner = Vec2::new(40.0, -30.0);
        assert!(looking(corner, corner + 30.0));
        assert!(!looking(corner, corner + 0.3));
        assert!(!looking(corner, corner + 900.0));
    }

    #[test]
    fn a_model_has_only_its_outermost_lines() {
        let [low, high] = [Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 1.0)];
        let shape = map_api::ModelShape {
            min: low,
            max: high,
            opaque: Vec::new(),
        };
        let ring = (0..16).map(|i| {
            let angle = i as f32 * std::f32::consts::FRAC_PI_8;
            Vec3::new(angle.cos(), angle.sin(), (i % 2) as f32)
        });
        let reach = map_api::Reach::of(ring).unwrap();
        let map = "isotope-map 1\nspawn at 9 9 0\nmodel a at 0 0 0\n\
            entity door name gate\nmodel a at 5 0 0 turn 45 solid none entity gate\n\
            model lost at 9 0 0";
        let mut map = map_text::parse(map.as_bytes()).unwrap();
        for model in &mut map.models[..2] {
            model.shape = Some(shape.clone().into());
            model.brushes = reach.place(model).into_iter().collect();
        }
        let new = |side| Drawing::new(side, &map, &EntityTypes::default());
        let above = new(Side::Above);
        let [barrel, turned] = &above.shapes[..] else {
            panic!("{} shapes", above.shapes.len());
        };
        // What players bump into, and else the box around it.
        assert_eq!((barrel.entity, barrel.lines.len()), (None, 8));
        assert_eq!((turned.entity, turned.lines.len()), (Some(0), 4));
        assert!((turned.max.y - 2f32.sqrt()).abs() < 1e-5);
        assert_eq!(new(Side::Front).shapes[1].lines.len(), 4);
        let pick = |x, y| above.pick(Vec2::new(x, y), 0.01, None);
        assert_eq!(pick(5.0, 1.3), Some(0));
        assert_eq!(pick(6.0, 1.0), None, "beside the turned box");
        assert_eq!(pick(0.0, 0.0), None);
    }

    #[test]
    fn a_click_finds_shapes_of_entities_and_marks() {
        let [above, ..] = drawings(
            "box min -9 -9 -1 max 9 9 0 texture a\n\
             entity door name big\n\
             box min 0 0 0 max 6 6 1 texture a entity big\n\
             entity door name small\n\
             wedge min 1 1 2 max 3 3 3 texture a rises +x entity small\n\
             entity sound origin \"-5 -5 0\"\n\
             entity trigger min \"-4 4 0\" max \"-2 6 1\"\n\
             entity sound origin \"NaN 0 0\"\n\
             entity sound origin \"1e30 0 0\"\n\
             entity music",
        );
        let pick = |x, y, selected| above.pick(Vec2::new(x, y), 0.1, selected);
        assert_eq!(above.marks.len(), 2);
        assert_eq!(pick(-8.0, 0.0, None), None);
        assert_eq!(pick(5.0, 5.0, None), Some(0));
        assert_eq!(pick(6.05, 5.0, None), Some(0));
        assert_eq!(pick(6.2, 5.0, None), None);
        // The smaller one first, and then in turn.
        assert_eq!(pick(2.0, 1.5, None), Some(1));
        assert_eq!(pick(2.0, 1.5, Some(1)), Some(0));
        assert_eq!(pick(2.0, 1.5, Some(0)), Some(1));
        assert_eq!(pick(5.0, 5.0, Some(0)), Some(0));
        assert_eq!(pick(-5.05, -5.0, None), Some(2));
        assert_eq!(pick(-2.5, 4.5, None), Some(3));
    }

    #[test]
    fn only_the_inside_of_a_slanted_outline_counts() {
        let [_, front, _] = drawings(
            "entity door name ramp\nwedge min 0 0 0 max 4 2 4 texture a rises +x entity ramp",
        );
        assert_eq!(front.pick(Vec2::new(3.0, 1.0), 0.1, None), Some(0));
        assert_eq!(front.pick(Vec2::new(1.0, 3.0), 0.1, None), None);
    }

    fn place() -> Place {
        Place::around(
            Vec2::new(-10.0, 0.0),
            Vec2::new(30.0, 10.0),
            Vec2::new(400.0, 300.0),
        )
    }

    #[test]
    fn a_view_starts_with_everything_in_it() {
        let place = place();
        assert_eq!(place.middle, Vec2::new(10.0, 5.0));
        assert_eq!(place.scale, 9.0);
        assert!(
            place
                .to_screen(Vec2::new(30.0, 10.0))
                .distance(Vec2::new(180.0, -45.0))
                < 1e-3
        );
        let p = Vec2::new(12.0, 1.0);
        assert!(place.to_map(place.to_screen(p)).distance(p) < 1e-4);
    }

    #[test]
    fn dragging_and_zooming_keep_the_map_under_the_pointer() {
        let mut place = place();
        let pointer = Vec2::new(-70.0, 40.0);
        let there = place.to_map(pointer);
        place.drag(Vec2::new(30.0, -20.0));
        let pointer = pointer + Vec2::new(30.0, -20.0);
        assert!(place.to_map(pointer).distance(there) < 1e-3);
        for factor in [1.5, 0.2, 1e9, 1e-9] {
            place.zoom(factor, pointer);
            assert!(place.to_map(pointer).distance(there) < 1e-2, "{factor}");
        }
        assert_eq!(place.scale, Place::MIN_SCALE);
    }

    #[test]
    fn only_the_part_in_view_is_left_of_a_line() {
        let place = Place {
            middle: Vec2::ZERO,
            scale: 10.0,
            size: Vec2::splat(20.0),
        };
        let cut = |a: (f32, f32), b: (f32, f32)| place.cut([a.into(), b.into()]);
        let line = |a: (f32, f32), b: (f32, f32)| Some([a.into(), b.into()]);
        assert_eq!(cut((-9.0, 0.5), (9.0, 0.5)), line((-1.0, 0.5), (1.0, 0.5)));
        assert_eq!(
            cut((-4.0, -4.0), (0.5, 0.5)),
            line((-1.0, -1.0), (0.5, 0.5))
        );
        assert_eq!(cut((-9.0, 1.5), (9.0, 1.5)), None);
        // Its bounds reach into the view, but the line does not.
        assert_eq!(cut((0.0, 3.0), (3.0, 0.0)), None);
    }

    #[test]
    fn the_grid_gets_coarser_further_away() {
        let mut place = place();
        for (scale, step) in [
            (1000.0, 0.01),
            (100.0, 0.1),
            (40.0, 0.5),
            (9.0, 2.0),
            (0.1, 100.0),
        ] {
            place.scale = scale;
            assert!(
                (place.grid() / step - 1.0).abs() < 1e-4,
                "{scale}: {}",
                place.grid()
            );
        }
    }
}
