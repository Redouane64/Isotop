// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Areas, Eyes, MAX_AREAS, MAX_BOXES, Node, Place, Visibility};
use glam::Vec3;
use map_api::{MAX_COORDINATE, Plane};

/// The corners of the box, 3 numbers each, and the number of areas.
const HEAD: usize = 7 * 4;
/// The plane, and the two children: twice their index, plus 1 for areas.
const NODE: usize = 6 * 4;

/// The box around the places where someone can be in an area, and how it is divided.
const AROUND: usize = 9 * 4;

/// After the head come the nodes, one fewer than areas, and for each area a row
/// of bits that says which ones it sees. Then comes for each area the box where
/// someone can be, and after all of these a row for each smaller box in them.
impl Visibility {
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for n in self.min.to_array().into_iter().chain(self.max.to_array()) {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend((self.areas() as u32).to_le_bytes());
        for Node { plane, children } in &self.nodes {
            for n in plane.normal.extend(plane.distance).to_array() {
                bytes.extend(n.to_le_bytes());
            }
            for child in children {
                let number = match child {
                    Place::Node(index) => index * 2,
                    Place::Area(index) => index * 2 + 1,
                };
                bytes.extend((number as u32).to_le_bytes());
            }
        }
        let rows = self.visible.iter();
        bytes.extend(rows.flat_map(|row| row.encode(self.areas())));
        for eyes in &self.eyes {
            let numbers = eyes.min.to_array().into_iter().chain(eyes.max.to_array());
            bytes.extend(numbers.flat_map(|n| n.to_le_bytes()));
            bytes.extend(eyes.counts.iter().flat_map(|&n| (n as u32).to_le_bytes()));
        }
        let rows = self.eyes.iter().flat_map(|eyes| &eyes.seen);
        bytes.extend(rows.flat_map(|row| row.encode(self.areas())));
        bytes
    }

    /// Reads one from the start of a file, and returns the rest of the file. The file
    /// doesn't say which outer sides of the map are closed.
    /// What it accepts can be used without any danger, but whether it belongs to
    /// a certain map is not known.
    pub fn decode(bytes: &[u8]) -> Result<(Self, &[u8]), String> {
        let short = "ends too early";
        let (head, rest) = bytes.split_first_chunk::<HEAD>().ok_or(short)?;
        let numbers = head.as_chunks::<4>().0;
        let number = |i: usize| f32::from_le_bytes(numbers[i]);
        let min = Vec3::from_array([0, 1, 2].map(number));
        let max = Vec3::from_array([3, 4, 5].map(number));
        let inside = |p: Vec3| p.abs().cmple(Vec3::splat(MAX_COORDINATE)).all();
        if !inside(min) || !inside(max) || !min.cmple(max).all() {
            return Err("has a map of an impossible size".into());
        }
        let areas = u32::from_le_bytes(numbers[6]) as usize;
        if !(1..=MAX_AREAS).contains(&areas) {
            return Err("has too many or no areas".into());
        }
        let nodes = rest.split_at_checked((areas - 1) * NODE).ok_or(short)?;
        let row = areas.div_ceil(8);
        let rows = nodes.1.split_at_checked(areas * row).ok_or(short)?;

        let nodes: Vec<Node> = nodes.0.as_chunks().0.iter().map(node).collect();
        // Each is the child of one earlier node, so no search goes in circles.
        let mut has_parent = [vec![false; areas - 1], vec![false; areas]];
        for (parent, node) in nodes.iter().enumerate() {
            let Plane { normal, distance } = node.plane;
            if !((normal.length() - 1.0).abs() < 1e-3 && distance.is_finite()) {
                return Err("has an impossible plane".into());
            }
            for child in node.children {
                let known = match child {
                    Place::Node(index) if index <= parent => None,
                    Place::Node(index) => has_parent[0].get_mut(index),
                    Place::Area(index) => has_parent[1].get_mut(index),
                };
                if known.is_none_or(|known| std::mem::replace(known, true)) {
                    return Err("has areas in an impossible order".into());
                }
            }
        }
        let mut visible = Vec::with_capacity(areas);
        for (area, row) in rows.0.chunks_exact(row).enumerate() {
            let row = Areas::decode(row, areas).ok_or("sees areas that do not exist")?;
            if !row.has(area) {
                return Err("has an area that does not see itself".into());
            }
            visible.push(row);
        }
        let boxes = rows.1.split_at_checked(areas * AROUND).ok_or(short)?;
        let mut rest = boxes.1;
        let mut eyes = Vec::with_capacity(areas);
        let mut left = MAX_BOXES.max(areas);
        for (area, around) in boxes.0.as_chunks::<AROUND>().0.iter().enumerate() {
            let numbers = around.as_chunks::<4>().0;
            let number = |i: usize| f32::from_le_bytes(numbers[i]);
            let min = Vec3::from_array([0, 1, 2].map(number));
            let max = Vec3::from_array([3, 4, 5].map(number));
            let counts = [6, 7, 8].map(|i| u32::from_le_bytes(numbers[i]) as usize);
            let count = counts
                .iter()
                .try_fold(1, |all: usize, n| all.checked_mul(*n));
            let is_box = min.is_finite() && max.is_finite() && min.cmple(max).all();
            let count = count.filter(|count| *count <= left && is_box);
            let count = count.ok_or("has places for eyes that are impossible")?;
            left -= count;
            let rows = rest.split_at_checked(count * row).ok_or(short)?;
            rest = rows.1;
            let mut seen = Vec::with_capacity(count);
            for row in rows.0.chunks_exact(row) {
                let row = Areas::decode(row, areas).ok_or("sees areas that do not exist")?;
                if !row.has(area) {
                    return Err("has an area that does not see itself".into());
                }
                seen.push(row);
            }
            eyes.push(Eyes {
                min,
                max,
                counts,
                seen,
            });
        }
        let visibility = Self {
            min,
            max,
            closed: [false; 6],
            nodes,
            visible,
            eyes,
        };
        Ok((visibility, rest))
    }
}

fn node(bytes: &[u8; NODE]) -> Node {
    let bytes = bytes.as_chunks::<4>().0;
    let number = |i: usize| f32::from_le_bytes(bytes[i]);
    let child = |i: usize| {
        let number = u32::from_le_bytes(bytes[i]) as usize;
        match number % 2 {
            0 => Place::Node(number / 2),
            _ => Place::Area(number / 2),
        }
    };
    Node {
        plane: Plane {
            normal: Vec3::from_array([0, 1, 2].map(number)),
            distance: number(3),
        },
        children: [child(4), child(5)],
    }
}
