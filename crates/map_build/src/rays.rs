// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds what a straight line meets in a map.
//!
//! Everything here gives the same result on every computer, so it uses no
//! functions that differ between systems, such as `f32::sin`.

use crate::tree::{Boxed, Line, Tree};
use glam::Vec3;
use map_api::{Brush, Plane};

/// Shapes grow by this much, so that no line slips between two that touch.
const GROW: f32 = 5e-4;
/// For more shapes than this, the tree is faster than looking at each.
const MANY: usize = 24;

/// Shapes in a tree of boxes.
pub struct Rays {
    tree: Tree,
    /// In the order of the tree.
    shapes: Vec<Shape>,
    planes: Vec<Plane>,
}

#[derive(Clone)]
struct Shape {
    min: Vec3,
    max: Vec3,
    /// Position in the list that `Rays::new` got.
    brush: u32,
    /// In `Rays::planes`. None if the box around it is the shape.
    planes: std::ops::Range<u32>,
}

/// What a line meets first.
pub struct Hit {
    pub distance: f32,
    pub brush: usize,
}

impl Rays {
    pub fn new<'a>(brushes: impl IntoIterator<Item = &'a Brush>) -> Self {
        let (mut boxes, mut shapes, mut planes) = (Vec::new(), Vec::new(), Vec::new());
        for (i, brush) in brushes.into_iter().enumerate() {
            let is_straight = |plane: &Plane| plane.normal.abs().max_element() == 1.0;
            let first = planes.len() as u32;
            if !brush.faces().iter().all(|face| is_straight(&face.plane)) {
                planes.extend(brush.faces().iter().map(|face| Plane {
                    distance: face.plane.distance + GROW,
                    ..face.plane
                }));
            }
            let (min, max) = brush.bounds();
            let (min, max, brush) = (min - GROW, max + GROW, i as u32);
            boxes.push(Boxed {
                min,
                max,
                index: brush,
            });
            shapes.push(Shape {
                min,
                max,
                brush,
                planes: first..planes.len() as u32,
            });
        }
        let tree = Tree::new(&mut boxes, usize::MAX);
        let shapes = boxes.iter().map(|b| shapes[b.index as usize].clone());
        Self {
            tree,
            shapes: shapes.collect(),
            planes,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    /// Calls `meet` with the position of every shape on a line, and with where the line enters
    /// and leaves it. It returns how much further to look.
    fn follow(
        &self,
        line: &Line,
        end: f32,
        work: &mut u64,
        mut meet: impl FnMut(usize, f32, f32) -> f32,
    ) {
        self.tree.follow(line, end, work, |range, mut end, work| {
            for i in range {
                let shape = &self.shapes[i];
                *work += 1 + u64::from(shape.planes.end - shape.planes.start) / 4;
                let (enter, leave) = self.cross(line, shape);
                if enter <= leave && leave >= 0.0 && enter <= end {
                    end = meet(i, enter, leave);
                }
            }
            end
        });
    }

    /// Where a line enters and leaves a shape.
    fn cross(&self, line: &Line, shape: &Shape) -> (f32, f32) {
        let (mut enter, mut leave) = line.cross(shape.min, shape.max);
        if enter > leave {
            return (enter, leave);
        }
        for plane in &self.planes[shape.planes.start as usize..shape.planes.end as usize] {
            let height = plane.normal.dot(line.from) - plane.distance;
            let slope = plane.normal.dot(line.along);
            if slope < 0.0 {
                enter = enter.max(-height / slope);
            } else if slope > 0.0 {
                leave = leave.min(-height / slope);
            } else if height > 0.0 {
                return (1.0, 0.0);
            }
        }
        (enter, leave)
    }

    /// The first shape that a line from a point meets, up to a distance. A line
    /// that starts in a shape meets that one at once.
    pub fn first(&self, from: Vec3, along: Vec3, end: f32, work: &mut u64) -> Option<Hit> {
        let mut hit: Option<Hit> = None;
        self.follow(&Line::new(from, along), end, work, |shape, enter, _| {
            let (distance, brush) = (enter.max(0.0), self.shapes[shape].brush as usize);
            let is_closer = hit.as_ref().is_none_or(|hit| {
                distance < hit.distance || distance == hit.distance && brush < hit.brush
            });
            if is_closer {
                hit = Some(Hit { distance, brush });
            }
            hit.as_ref().map_or(end, |hit| hit.distance)
        });
        hit
    }

    /// Whether any shape is between two points.
    pub fn is_blocked(&self, from: Vec3, to: Vec3, work: &mut u64) -> bool {
        let mut blocked = false;
        self.follow(&Line::new(from, to - from), 1.0, work, |_, _, _| {
            blocked = true;
            // Nothing else matters.
            -1.0
        });
        blocked
    }

    /// The same, but looks first at the shape that was in between the last time.
    /// For lines close to each other, that is often the one.
    pub fn is_blocked_again(
        &self,
        from: Vec3,
        to: Vec3,
        last: &mut Option<usize>,
        work: &mut u64,
    ) -> bool {
        let line = Line::new(from, to - from);
        if let Some(last) = *last {
            *work += 1;
            let (enter, leave) = self.cross(&line, &self.shapes[last]);
            if enter <= leave && leave >= 0.0 && enter <= 1.0 {
                return true;
            }
        }
        let before = *last;
        *last = None;
        self.follow(&line, 1.0, work, |i, _, _| {
            *last = Some(i);
            -1.0
        });
        let is_blocked = last.is_some();
        *last = last.or(before);
        is_blocked
    }

    /// Every shape between two points, in no useful order.
    pub fn all(&self, from: Vec3, to: Vec3, work: &mut u64, mut meet: impl FnMut(usize)) {
        self.follow(&Line::new(from, to - from), 1.0, work, |shape, _, _| {
            meet(self.shapes[shape].brush as usize);
            1.0
        });
    }

    /// Whether a point is inside a shape or on its surface.
    pub fn has(&self, point: Vec3, work: &mut u64) -> bool {
        self.is_blocked(point, point, work)
    }

    /// The shapes whose boxes touch a box, in order.
    pub fn near(&self, min: Vec3, max: Vec3) -> Vec<usize> {
        let found = self.within(min, max).into_iter();
        let mut found: Vec<usize> = found.map(|i| self.shapes[i].brush as usize).collect();
        found.sort_unstable();
        found
    }

    /// The same for `Part`: their positions in `shapes`.
    fn within(&self, min: Vec3, max: Vec3) -> Vec<usize> {
        let mut found = Vec::new();
        let mut waiting = vec![0];
        let touches = |a: Vec3, b: Vec3| a.cmple(max).all() && b.cmpge(min).all();
        while let Some(node) = waiting.pop() {
            let Some(node) = self.tree.nodes.get(node) else {
                break; // There are no shapes.
            };
            let first = node.first as usize;
            if !touches(node.min, node.max) {
                continue;
            }
            match node.count as usize {
                0 => waiting.extend([first, first + 1]),
                count => {
                    found.extend((first..first + count).filter(|&i| {
                        let Shape { min, max, .. } = self.shapes[i];
                        touches(min, max)
                    }));
                }
            }
        }
        found
    }

    /// What is in a box, to look faster at many short lines in there.
    pub fn part(&self, min: Vec3, max: Vec3, work: &mut u64) -> Part<'_> {
        let near = self.within(min, max);
        *work += 20 + near.len() as u64;
        Part {
            rays: self,
            min,
            max,
            near,
        }
    }
}

/// The shapes that touch a box.
pub struct Part<'a> {
    rays: &'a Rays,
    min: Vec3,
    max: Vec3,
    near: Vec<usize>,
}

impl Part<'_> {
    /// Whether any shape is between two points. It is faster in the box.
    pub fn is_blocked(&self, from: Vec3, to: Vec3, work: &mut u64) -> bool {
        let is_in = |p: Vec3| p.cmpge(self.min).all() && p.cmple(self.max).all();
        if self.near.len() > MANY || !is_in(from) || !is_in(to) {
            return self.rays.is_blocked(from, to, work);
        }
        let line = Line::new(from, to - from);
        self.near.iter().any(|&i| {
            *work += 1;
            let (enter, leave) = self.rays.cross(&line, &self.rays.shapes[i]);
            enter <= leave && leave >= 0.0 && enter <= 1.0
        })
    }

    pub fn has(&self, point: Vec3, work: &mut u64) -> bool {
        self.is_blocked(point, point, work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    /// The tree must find what looking at every shape finds.
    #[test]
    fn it_misses_no_shape() {
        let mut random = 1u64;
        let mut number = |low: f32, high: f32| {
            random = random
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            low + (random >> 40) as f32 / (1u64 << 24) as f32 * (high - low)
        };
        let mut text = String::from("isotope-map 1\nspawn at 0 0 0\n");
        for i in 0..200 {
            let [x, y, z] = [(); 3].map(|()| number(-10.0, 9.0));
            let [a, b, c] = [(); 3].map(|()| number(0.01, 3.0));
            let kind = ["box", "wedge rises +y", "box turn 33"][i % 3];
            let (a, b, c) = (x + a, y + b, z + c);
            writeln!(text, "{kind} min {x} {y} {z} max {a} {b} {c} texture a").unwrap();
        }
        let map = map_text::parse(text.as_bytes()).unwrap();
        let rays = Rays::new(&map.brushes);
        let singles: Vec<_> = map.brushes.iter().map(|b| Rays::new([b])).collect();
        let (mut hits, mut work, mut last) = (0, 0, None);
        for _ in 0..2000 {
            let [a, b] = [(); 2].map(|()| Vec3::from([(); 3].map(|()| number(-14.0, 14.0))));
            let first = rays.first(a, b - a, 1.0, &mut work);
            let mut all = Vec::new();
            rays.all(a, b, &mut 0, |brush| all.push(brush));
            all.sort_unstable();
            let slowly = singles.iter().enumerate();
            let slowly = slowly.filter_map(|(i, s)| Some((s.first(a, b - a, 1.0, &mut 0)?, i)));
            let slowly: Vec<_> = slowly.map(|(hit, i)| (hit.distance, i)).collect();
            assert_eq!(all, slowly.iter().map(|(_, i)| *i).collect::<Vec<_>>());
            let nearest = slowly.into_iter().min_by(|x, y| x.partial_cmp(y).unwrap());
            assert_eq!(first.map(|hit| (hit.distance, hit.brush)), nearest);
            assert_eq!(rays.is_blocked(a, b, &mut 0), nearest.is_some());
            let again = rays.is_blocked_again(a, b, &mut last, &mut 0);
            assert_eq!(again, nearest.is_some());
            let inside = map.brushes.iter().any(|brush| brush.contains(a));
            assert!(rays.has(a, &mut 0) || !inside);
            let part = rays.part(a.min(b), a.max(b), &mut 0);
            assert_eq!(part.is_blocked(a, b, &mut 0), nearest.is_some());
            hits += usize::from(nearest.is_some());
        }
        assert!((400..1900).contains(&hits), "{hits}");
        assert!(work < 2000 * 100, "{work} is no faster than looking at all");
    }

    #[test]
    fn shapes_that_are_all_the_same_make_no_deep_tree() {
        let map = "isotope-map 1\nspawn at 0 0 0\n".to_owned();
        let map = map + &"box min 0 0 0 max 1 1 1 texture a\n".repeat(4000);
        let map = map_text::parse(map.as_bytes()).unwrap();
        let rays = Rays::new(&map.brushes);
        let hit = rays.first(Vec3::splat(-1.0), Vec3::ONE, 2.0, &mut 0);
        assert_eq!(hit.unwrap().brush, 0);
        let mut count = 0;
        rays.all(Vec3::ZERO, Vec3::ONE, &mut 0, |_| count += 1);
        assert_eq!(count, 4000);
    }
}
