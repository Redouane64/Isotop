// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Areas, Eyes, MAX_AREAS, Node, Place, Visibility};
use glam::Vec3;
use map_api::{MAX_COORDINATE, Plane};

/// The corners of the box, 3 numbers each, and the number of areas.
const HEAD: usize = 7 * 4;
/// The plane, and the two children: twice their index, plus 1 for areas.
const NODE: usize = 6 * 4;

/// The box around the places where someone can be in an area.
const AROUND: usize = 6 * 4;

/// After the head come the nodes, one fewer than areas, and for each area a row
/// of bits that says which ones it sees. Then comes for each area the box where
/// someone can be, or one that is too small for anything, and after all of
/// these for each a row with what they see from there.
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
        for Eyes { around, .. } in &self.eyes {
            let (min, max) = around.unwrap_or((Vec3::MAX, Vec3::MIN));
            let numbers = min.to_array().into_iter().chain(max.to_array());
            bytes.extend(numbers.flat_map(|n| n.to_le_bytes()));
        }
        let rows = self.eyes.iter().map(|eyes| &eyes.seen);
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
        let rows = boxes.1.split_at_checked(areas * row).ok_or(short)?;
        let mut eyes = Vec::with_capacity(areas);
        let boxes = boxes.0.as_chunks::<AROUND>().0;
        for (area, (around, row)) in boxes.iter().zip(rows.0.chunks_exact(row)).enumerate() {
            let numbers = around.as_chunks::<4>().0;
            let number = |i: usize| f32::from_le_bytes(numbers[i]);
            let min = Vec3::from_array([0, 1, 2].map(number));
            let max = Vec3::from_array([3, 4, 5].map(number));
            let around = min.cmple(max).all().then_some((min, max));
            let seen = Areas::decode(row, areas).ok_or("sees areas that do not exist")?;
            if around.is_some() && !seen.has(area) {
                return Err("has an area that does not see itself".into());
            }
            eyes.push(Eyes { around, seen });
        }
        let visibility = Self {
            min,
            max,
            closed: [false; 6],
            nodes,
            visible,
            eyes,
        };
        Ok((visibility, rows.1))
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
