// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds which of many boxes are near a place, without looking at each of them.
//!
//! For things that never move, such as most shapes of a map.

use glam::Vec3;

/// The smallest and the largest corner.
pub type Box3 = (Vec3, Vec3);

/// Every node holds the boxes of the nodes after it, up to `next`. It is half of
/// what the node above holds, so the tree is never deep.
pub struct BoxTree {
    nodes: Vec<Node>,
}

struct Node {
    min: Vec3,
    max: Vec3,
    /// Where to go on without looking into this node.
    next: u32,
    /// Position in the list that `BoxTree::new` got, or `INNER`.
    item: u32,
}

const INNER: u32 = u32::MAX;

impl BoxTree {
    /// Any numbers are allowed. A box counts as endless where it is not a number.
    pub fn new(boxes: impl IntoIterator<Item = Box3>) -> Self {
        let leaf = |(item, (min, max)): (usize, Box3)| Node {
            min: Vec3::select(min.is_nan_mask(), Vec3::NEG_INFINITY, min),
            max: Vec3::select(max.is_nan_mask(), Vec3::INFINITY, max),
            next: 0,
            item: item as u32,
        };
        let mut leaves: Vec<Node> = boxes.into_iter().enumerate().map(leaf).collect();
        let count = (leaves.len() * 2).saturating_sub(1);
        // `INNER` and all positions must fit.
        assert!(count < INNER as usize, "too many boxes");
        let mut nodes = Vec::with_capacity(count);
        add(&mut nodes, &mut leaves);
        Self { nodes }
    }

    /// The positions of all boxes that overlap or touch the one from `min` to
    /// `max`, in ascending order.
    pub fn near(&self, min: Vec3, max: Vec3) -> Vec<usize> {
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(node) = self.nodes.get(at) {
            // Not the other way round, so that nothing is beside what is not a number.
            if max.cmplt(node.min).any() || min.cmpgt(node.max).any() {
                at = node.next as usize;
                continue;
            }
            if node.item != INNER {
                found.push(node.item as usize);
            }
            at += 1;
        }
        found.sort_unstable();
        found
    }
}

fn add(nodes: &mut Vec<Node>, leaves: &mut [Node]) {
    let start = nodes.len();
    let (mut min, mut max) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let (mut low, mut high) = (min, max);
    for leaf in leaves.iter() {
        (min, max) = (min.min(leaf.min), max.max(leaf.max));
        (low, high) = (low.min(middle(leaf)), high.max(middle(leaf)));
    }
    let item = match leaves {
        [] => return,
        [leaf] => leaf.item,
        _ => INNER,
    };
    nodes.push(Node {
        min,
        max,
        next: 0,
        item,
    });
    if item == INNER {
        let size = high - low;
        let axis = (1..3).fold(0, |a, b| if size[b] > size[a] { b } else { a });
        let half = leaves.len() / 2;
        // The position decides between equals, so that the tree is always the same.
        leaves.select_nth_unstable_by(half, |a, b| {
            let places = middle(a)[axis].total_cmp(&middle(b)[axis]);
            places.then(a.item.cmp(&b.item))
        });
        let (left, right) = leaves.split_at_mut(half);
        add(nodes, left);
        add(nodes, right);
    }
    nodes[start].next = nodes.len() as u32;
}

fn middle(node: &Node) -> Vec3 {
    node.min / 2.0 + node.max / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }

        /// Mostly whole numbers, so that many boxes touch or are the same.
        fn number(&mut self) -> f32 {
            match self.next() % 400 {
                0 => f32::NAN,
                1 => f32::INFINITY,
                2 => f32::NEG_INFINITY,
                3 => f32::MAX,
                4 => f32::MIN,
                _ => (self.next() % 81) as f32 / 2.0 - 20.0,
            }
        }

        fn any_box(&mut self) -> Box3 {
            let min = Vec3::from([(); 3].map(|()| self.number()));
            let size = Vec3::from([(); 3].map(|()| (self.next() % 5) as f32));
            // Now and then, the corners are the wrong way round.
            match self.next() % 50 {
                0 => (min + size, min),
                _ => (min, min + size),
            }
        }
    }

    #[test]
    fn it_finds_what_looking_at_every_box_finds() {
        let mut random = Random(1);
        let mut total = 0;
        for count in (0..40).chain([100, 1000]) {
            for _ in 0..20 {
                let boxes: Vec<Box3> = (0..count).map(|_| random.any_box()).collect();
                let tree = BoxTree::new(boxes.iter().copied());
                for _ in 0..50 {
                    let (min, max) = random.any_box();
                    let is_beside = |b: &Box3| max.cmplt(b.0).any() || min.cmpgt(b.1).any();
                    let slowly = (0..count).filter(|i| !is_beside(&boxes[*i]));
                    let slowly: Vec<usize> = slowly.collect();
                    assert_eq!(tree.near(min, max), slowly);
                    total += slowly.len();
                }
            }
        }
        assert!(total > 2_000, "{total}");
    }

    /// As many as a map can have, in the worst places.
    #[test]
    fn no_boxes_make_a_deep_or_large_tree() {
        const COUNT: usize = 8192;
        let same = |_| (Vec3::ZERO, Vec3::ONE);
        let nowhere = |_| (Vec3::NAN, Vec3::NAN);
        let endless = |_| (Vec3::NEG_INFINITY, Vec3::INFINITY);
        let growing = |i: usize| (Vec3::ZERO, Vec3::splat(1.01f32.powi(i as i32)));
        let shapes: [&dyn Fn(usize) -> Box3; 4] = [&same, &nowhere, &endless, &growing];
        for shape in shapes {
            let tree = BoxTree::new((0..COUNT).map(shape));
            assert_eq!(tree.nodes.len(), 2 * COUNT - 1);
            assert_eq!(depth(&tree, 0), 14);
            assert_eq!(tree.near(Vec3::ONE, Vec3::ONE).len(), COUNT);
        }
    }

    fn depth(tree: &BoxTree, node: usize) -> usize {
        if tree.nodes[node].item != INNER {
            return 1;
        }
        let left = node + 1;
        let right = tree.nodes[left].next as usize;
        1 + depth(tree, left).max(depth(tree, right))
    }

    #[test]
    fn it_looks_at_few_of_many_boxes() {
        let side = 100;
        let corner = |i| Vec3::new((i % side) as f32, (i / side) as f32, 0.0) * 4.0;
        let floor = (Vec3::splat(-1.0), Vec3::new(400.0, 400.0, 0.0));
        let crates = (0..side * side).map(|i| (corner(i), corner(i) + 1.0));
        let tree = BoxTree::new([floor].into_iter().chain(crates));
        let at = Vec3::new(200.5, 200.5, 0.5);
        assert_eq!(tree.near(at, at), [1 + 50 * side + 50]);
        let (mut node, mut steps) = (0, 0);
        while let Some(Node { min, max, next, .. }) = tree.nodes.get(node) {
            let is_beside = at.cmplt(*min).any() || at.cmpgt(*max).any();
            node = if is_beside { *next as usize } else { node + 1 };
            steps += 1;
        }
        assert!(steps < 100, "{steps}");
    }
}
