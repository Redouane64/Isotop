// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A tree of boxes, to find quickly which of many things a straight line may meet.

use glam::Vec3;
use std::ops::Range;

/// Things that are looked at together.
const GROUP: usize = 3;
/// From this depth on, groups are halved, so that none can be deeper than
/// `STACK`.
const MAX_UNEVEN: usize = 40;
const STACK: usize = 64;

/// Holds only positions. The things are in a list of its owner.
pub struct Tree {
    pub nodes: Vec<Node>,
}

#[derive(Clone, Copy)]
pub struct Node {
    pub min: Vec3,
    pub max: Vec3,
    /// The first of `count` things, or of two nodes if `count` is 0.
    pub first: u32,
    pub count: u32,
}

/// The box around a thing.
pub struct Boxed {
    pub min: Vec3,
    pub max: Vec3,
    /// Which thing it is. Each has another one.
    pub index: u32,
}

pub struct Line {
    pub from: Vec3,
    pub along: Vec3,
    inverse: Vec3,
}

impl Line {
    pub fn new(from: Vec3, along: Vec3) -> Self {
        // Without zeros, no box test can divide zero by zero.
        let safe = |n: f32| if n.abs() < 1e-12 { 1e-12 } else { n };
        let along = Vec3::new(safe(along.x), safe(along.y), safe(along.z));
        Self {
            from,
            along,
            inverse: 1.0 / along,
        }
    }

    /// Where it enters and leaves a box.
    pub fn cross(&self, min: Vec3, max: Vec3) -> (f32, f32) {
        let (a, b) = (
            (min - self.from) * self.inverse,
            (max - self.from) * self.inverse,
        );
        (a.min(b).max_element(), a.max(b).min_element())
    }
}

impl Tree {
    /// Puts the boxes in the order of the tree. Groups larger than `large` are only
    /// halved, which is much faster and hardly worse for many small things.
    pub fn new(boxes: &mut [Boxed], large: usize) -> Self {
        let mut tree = Self { nodes: Vec::new() };
        if !boxes.is_empty() {
            tree.nodes.push(Node {
                min: Vec3::ZERO,
                max: Vec3::ZERO,
                first: 0,
                count: 0,
            });
            tree.split(0, boxes, 0, 0, large);
        }
        tree
    }

    /// Fills a node with boxes, of which the first has the position `start`, and
    /// splits it where lines will meet the least.
    fn split(
        &mut self,
        node: usize,
        boxes: &mut [Boxed],
        start: usize,
        depth: usize,
        large: usize,
    ) {
        let (min, max) = bounds(boxes);
        self.nodes[node] = Node {
            min,
            max,
            first: start as u32,
            count: boxes.len() as u32,
        };
        if boxes.len() <= GROUP {
            return;
        }
        let mut best = (f32::MAX, 0, boxes.len() / 2);
        let middle = |b: &Boxed, axis: usize| b.min[axis] + b.max[axis];
        // The order must not depend on how the boxes were sorted before.
        let compare = |a: &Boxed, b: &Boxed, axis: usize| {
            let places = middle(a, axis).total_cmp(&middle(b, axis));
            places.then(a.index.cmp(&b.index))
        };
        let sort = |boxes: &mut [Boxed], axis| {
            boxes.sort_unstable_by(|a, b| compare(a, b, axis));
        };
        if boxes.len() > large {
            let size = max - min;
            let is_longest = |axis: &usize| size[*axis] == size.max_element();
            let axis = (0..3).find(is_longest).unwrap_or(0);
            // Which boxes are in each half is enough here. Smaller groups are sorted.
            boxes.select_nth_unstable_by(best.2, |a, b| compare(a, b, axis));
        } else {
            if depth < MAX_UNEVEN {
                for axis in 0..3 {
                    sort(boxes, axis);
                    // The cost of everything after a place, and then of all before it.
                    let mut after = vec![0.0; boxes.len()];
                    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
                    for (i, b) in boxes.iter().enumerate().rev() {
                        (low, high) = (low.min(b.min), high.max(b.max));
                        after[i] = surface(low, high) * (boxes.len() - i) as f32;
                    }
                    (low, high) = (Vec3::MAX, Vec3::MIN);
                    for (i, b) in boxes.iter().enumerate().take(boxes.len() - 1) {
                        (low, high) = (low.min(b.min), high.max(b.max));
                        let cost = surface(low, high) * (i + 1) as f32 + after[i + 1];
                        if cost < best.0 {
                            best = (cost, axis, i + 1);
                        }
                    }
                }
            }
            sort(boxes, best.1);
        }
        let first = self.nodes.len();
        self.nodes.extend([self.nodes[node]; 2]);
        self.nodes[node].first = first as u32;
        self.nodes[node].count = 0;
        let (low, high) = boxes.split_at_mut(best.2);
        self.split(first, low, start, depth + 1, large);
        self.split(first + 1, high, start + best.2, depth + 1, large);
    }

    /// Calls `meet` with the positions of every group whose box is on a line, and with
    /// how far to look. It returns how much further to look.
    pub fn follow(
        &self,
        line: &Line,
        mut end: f32,
        work: &mut u64,
        mut meet: impl FnMut(Range<usize>, f32, &mut u64) -> f32,
    ) {
        if self.nodes.is_empty() {
            return;
        }
        let mut waiting = [(0u32, 0.0f32); STACK];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let (node, start) = waiting[count];
            if start > end {
                continue;
            }
            *work += 1;
            let node = &self.nodes[node as usize];
            if node.count > 0 {
                let range = node.first as usize..(node.first + node.count) as usize;
                end = meet(range, end, work);
                continue;
            }
            let children = [node.first, node.first + 1].map(|child| {
                let Node { min, max, .. } = self.nodes[child as usize];
                let (enter, leave) = line.cross(min, max);
                let misses = enter > leave || leave < 0.0 || enter > end;
                (child, if misses { f32::MAX } else { enter })
            });
            // The nearer one comes first.
            let [a, b] = children;
            for child in if a.1 <= b.1 { [b, a] } else { [a, b] } {
                if child.1 < f32::MAX {
                    waiting[count] = child;
                    count += 1;
                }
            }
        }
    }
}

fn bounds(boxes: &[Boxed]) -> (Vec3, Vec3) {
    let start = (Vec3::MAX, Vec3::MIN);
    boxes
        .iter()
        .fold(start, |(min, max), b| (min.min(b.min), max.max(b.max)))
}

fn surface(min: Vec3, max: Vec3) -> f32 {
    let size = max - min;
    size.x * size.y + size.y * size.z + size.z * size.x
}
