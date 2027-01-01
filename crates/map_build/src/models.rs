// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds whether a model that the map places is between two points.
//!
//! Models only take light away that comes straight from a lamp, the sun or the sky.
//! What other surfaces reflect passes through them, and so does the light in the
//! air, or a model would get dark because of itself.

use crate::tree::{Boxed, Line, Tree};
use crate::workers::MAX_WORK;
use glam::{Mat3, Vec3};
use map_api::{Map, ModelShape, PlacedModel};
use std::sync::Arc;

/// Boxes around models grow by this much, in metres.
const GROW: f32 = 5e-4;
/// Those around triangles grow by this share of the model, for rounding.
const GROW_SHARE: f32 = 1e-5;
/// What is closer than this to where a line starts is not in its way. Or a triangle
/// that goes right through there would hide the light from some points and not from
/// others, because of rounding.
const TOO_NEAR: f32 = 1e-3;
/// Larger groups of triangles are only halved. A model can have many triangles, and
/// this happens again for each step of a light that someone moves.
const LARGE: usize = 64;
/// One task may be this much work, about a second. Thousands of models in the same
/// place can make a single one endless, before anybody adds up the work.
const MAX_TASK: u64 = 100_000_000;

/// The models that cast shadows: the different shapes, and for each model which of
/// them it has. All in the order of the map.
pub fn all(map: &Map) -> (Vec<&Arc<ModelShape>>, Vec<(usize, &PlacedModel)>) {
    let mut shapes: Vec<&Arc<ModelShape>> = Vec::new();
    let mut placed = Vec::new();
    // What belongs to an entity can move away, and its shadow could not.
    for model in map.models.iter().filter(|model| model.mover.is_none()) {
        let Some(shape) = model.shape.as_ref().filter(|s| !s.opaque.is_empty()) else {
            continue;
        };
        let known = shapes.iter().position(|known| Arc::ptr_eq(known, shape));
        let index = known.unwrap_or_else(|| {
            shapes.push(shape);
            shapes.len() - 1
        });
        placed.push((index, model));
    }
    (shapes, placed)
}

pub struct Models {
    /// Of the boxes around the placed ones.
    tree: Tree,
    /// In the order of the tree.
    placed: Vec<Placed>,
    shapes: Vec<Triangles>,
}

#[derive(Clone)]
struct Placed {
    min: Vec3,
    max: Vec3,
    position: Vec3,
    /// From the map to the model's own space, without `position`.
    back: Mat3,
    /// In `Models::shapes`.
    shape: usize,
}

/// A shape in its own space.
struct Triangles {
    tree: Tree,
    /// In the order of the tree.
    corners: Vec<[Vec3; 3]>,
}

/// What was in the way of a line: the model, and its triangle.
pub type Last = (usize, usize);

impl Models {
    pub fn new(map: &Map) -> Self {
        let (shapes, placed) = all(map);
        let placed = placed.into_iter().map(|(shape, model)| {
            let (min, max) = model.bounds();
            Placed {
                min: min - GROW,
                max: max + GROW,
                position: model.position,
                // It only turns, so this is the inverse.
                back: model.rotation.transpose() * (1.0 / model.scale),
                shape,
            }
        });
        let placed: Vec<Placed> = placed.collect();
        let boxes = placed.iter().zip(0..);
        let boxes = boxes.map(|(&Placed { min, max, .. }, index)| Boxed { min, max, index });
        let mut boxes: Vec<Boxed> = boxes.collect();
        Self {
            tree: Tree::new(&mut boxes, usize::MAX),
            placed: (boxes.iter().map(|b| placed[b.index as usize].clone())).collect(),
            shapes: shapes.into_iter().map(|s| Triangles::new(s)).collect(),
        }
    }

    /// Whether any model is between two points. It looks first at `last`, which was in
    /// between the last time. For lines close to each other, that is often the one.
    pub fn is_blocked(
        &self,
        from: Vec3,
        to: Vec3,
        last: &mut Option<Last>,
        work: &mut u64,
    ) -> bool {
        if self.placed.is_empty() {
            return false;
        }
        let along = to - from;
        let start = TOO_NEAR / along.length().max(TOO_NEAR);
        let line = Line::new(from, along);
        if let Some((model, triangle)) = *last {
            *work += 2;
            let model = &self.placed[model];
            let line = model.line(&line, start);
            if line.is_some_and(|line| meets(&line, self.shapes[model.shape].corners[triangle])) {
                return true;
            }
        }
        let mut found = None;
        self.tree.follow(&line, 1.0, work, |models, end, work| {
            for i in models {
                if *work > MAX_TASK {
                    // Now the map is refused, whatever comes out.
                    *work = (*work).max(MAX_WORK + 1);
                    return -1.0;
                }
                *work += 2;
                let model = &self.placed[i];
                let Some(line) = model.line(&line, start) else {
                    continue;
                };
                found = self.shapes[model.shape].meet(&line, work).map(|t| (i, t));
                if found.is_some() {
                    // Nothing else matters.
                    return -1.0;
                }
            }
            end
        });
        *last = found.or(*last);
        found.is_some()
    }
}

impl Placed {
    /// The part of a line after `start` that is in the box around the model, in the
    /// model's own space. It is short, so nothing gets lost by rounding there.
    fn line(&self, line: &Line, start: f32) -> Option<Line> {
        let (enter, leave) = line.cross(self.min, self.max);
        let (enter, leave) = (enter.max(start), leave.min(1.0));
        let from = line.from + line.along * enter - self.position;
        let along = line.along * (leave - enter);
        (enter < leave).then(|| Line::new(self.back * from, self.back * along))
    }
}

impl Triangles {
    fn new(shape: &ModelShape) -> Self {
        let far = shape.min.abs().max(shape.max.abs()).max_element();
        let boxes = shape
            .opaque
            .iter()
            .zip(0..)
            .map(|([a, b, c], index)| Boxed {
                min: a.min(*b).min(*c) - far * GROW_SHARE,
                max: a.max(*b).max(*c) + far * GROW_SHARE,
                index,
            });
        let mut boxes: Vec<Boxed> = boxes.collect();
        Self {
            tree: Tree::new(&mut boxes, LARGE),
            corners: (boxes.iter().map(|b| shape.opaque[b.index as usize])).collect(),
        }
    }

    /// Any triangle that a line meets.
    fn meet(&self, line: &Line, work: &mut u64) -> Option<usize> {
        let mut found = None;
        self.tree
            .follow(line, 1.0, work, |mut triangles, end, work| {
                // One takes longer than a box.
                *work += 2 * triangles.len() as u64;
                found = triangles.find(|&i| meets(line, self.corners[i]));
                if found.is_some() { -1.0 } else { end }
            });
        found
    }
}

/// Whether a line goes through a triangle, from either side.
fn meets(line: &Line, corners: [Vec3; 3]) -> bool {
    let [a, b, c] = corners.map(|corner| corner - line.from);
    // On which side of each edge it passes. Two triangles that share an edge get
    // exactly the opposite numbers for it, so nothing slips through in between.
    let side = |a: Vec3, b: Vec3| line.along.dot(a.cross(b));
    let sides = [side(a, b), side(b, c), side(c, a)];
    let is_through = sides.iter().all(|n| *n >= 0.0) || sides.iter().all(|n| *n <= 0.0);
    if !is_through {
        return false;
    }
    let normal = (b - a).cross(c - a);
    let (height, slope) = (normal.dot(a), normal.dot(line.along));
    // Where the line meets its plane. Not at all if it runs along it.
    slope != 0.0 && (0.0..=1.0).contains(&(height / slope))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The sides of a box.
    pub fn slab(min: Vec3, max: Vec3) -> ModelShape {
        let corner = |i: usize| {
            let far = [i & 1, i >> 1 & 1, i >> 2 & 1].map(|n| n as f32);
            min + (max - min) * Vec3::from(far)
        };
        let sides = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let halves = sides
            .iter()
            .flat_map(|&[a, b, c, d]| [[a, b, c], [a, c, d]]);
        ModelShape {
            min,
            max,
            opaque: halves.map(|half| half.map(corner)).collect(),
        }
    }

    /// Something round with 2 * `count`² triangles, around the origin.
    pub fn ball(count: usize) -> ModelShape {
        let corner = |x: usize, y: usize| {
            let up = std::f32::consts::PI * y as f32 / count as f32;
            let around = std::f32::consts::TAU * (x % count) as f32 / count as f32;
            Vec3::new(up.sin() * around.cos(), up.sin() * around.sin(), up.cos())
        };
        let sides = (0..count * count).flat_map(|i| {
            let (x, y) = (i % count, i / count);
            let [a, b] = [corner(x, y), corner(x + 1, y)];
            let [c, d] = [corner(x + 1, y + 1), corner(x, y + 1)];
            [[a, d, c], [a, c, b]]
        });
        ModelShape {
            min: Vec3::NEG_ONE,
            max: Vec3::ONE,
            opaque: sides.collect(),
        }
    }

    /// A map with these models, which all get this shape.
    pub fn map(text: &str, shape: ModelShape) -> Map {
        let text = format!("isotope-map 1\nspawn at 0 0 0\n{text}");
        let mut map = map_text::parse(text.as_bytes()).unwrap();
        let shape = Arc::new(shape);
        for model in &mut map.models {
            model.shape = Some(shape.clone());
        }
        map
    }

    /// The tree must find what looking at every triangle finds.
    #[test]
    fn it_misses_no_triangle() {
        let mut random = 1u64;
        let mut number = |low: f32, high: f32| {
            random = random
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            low + (random >> 40) as f32 / (1u64 << 24) as f32 * (high - low)
        };
        let mut shape = ball(30);
        // Without a part, or most lines through it would meet something.
        shape.opaque.retain(|[a, ..]| a.x < 0.3);
        let map = map(
            "model a at 1 2 3 turn 20 pitch 30 roll 40 scale 2\nmodel a at -3 0 0 scale 0.7",
            shape,
        );
        let models = Models::new(&map);
        let turned = map.models.iter().flat_map(|model| {
            let place = model.transform();
            let corners = model.shape.iter().flat_map(|shape| &shape.opaque);
            corners.map(move |t| t.map(|corner| place.transform_point3(corner)))
        });
        let turned: Vec<_> = turned.collect();
        let (mut hits, mut wrong, mut work, mut last) = (0, 0, 0, None);
        for _ in 0..4000 {
            let [a, b] = [(); 2].map(|()| Vec3::from([(); 3].map(|()| number(-5.0, 5.0))));
            let line = Line::new(a, b - a);
            let slowly = turned.iter().any(|corners| meets(&line, *corners));
            let found = models.is_blocked(a, b, &mut None, &mut work);
            assert_eq!(models.is_blocked(a, b, &mut last, &mut 0), found);
            hits += usize::from(found);
            // Rounding decides at the edge.
            wrong += usize::from(found != slowly);
        }
        assert!((400..3600).contains(&hits), "{hits}");
        assert!(wrong <= 2, "{wrong}");
        assert!(work < 4000 * 100, "{work} is no faster than looking at all");
    }

    #[test]
    fn nothing_slips_through_between_triangles() {
        let map = map("model a at 300 -200 7 turn 33 pitch 21 scale 0.5", ball(24));
        let models = Models::new(&map);
        let middle = map.models[0].position;
        let place = map.models[0].transform();
        // Exactly through all edges and corners, from the inside and the outside.
        for corners in &map.models[0].shape.as_ref().unwrap().opaque {
            let [a, b, c] = corners.map(|corner| place.transform_point3(corner));
            for target in [a, b, c, (a + b) / 2.0, (b + c) / 2.0, (c + a) / 2.0] {
                let far = middle + (target - middle) * 8.0;
                for (from, to) in [(middle, far), (far, middle)] {
                    assert!(models.is_blocked(from, to, &mut None, &mut 0), "{target}");
                }
            }
        }
    }

    #[test]
    fn models_with_one_shape_share_its_triangles() {
        let mut map = map(&"model a at 0 0 0\n".repeat(5), ball(4));
        map.models[1].shape = Some(Arc::new(ball(5)));
        map.models[3].shape = None;
        map.models[4].mover = Some(0);
        let (shapes, placed) = all(&map);
        assert_eq!(shapes.len(), 2);
        let which: Vec<usize> = placed.iter().map(|(shape, _)| *shape).collect();
        assert_eq!(which, [0, 1, 0]);
    }
}
