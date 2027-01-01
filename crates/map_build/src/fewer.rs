// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Joins small parts of a map. Every part that is in the picture needs a command of its
//! own to the graphics card, and preparing one takes the processor as long as the card
//! needs for hundreds of triangles. So a few triangles that are hidden cost less than one
//! command more.

use crate::Part;
use glam::Vec3;
use map_visibility::Visibility;
use std::collections::BTreeMap;

/// How many hidden triangles are worth one command less.
const TRIANGLES: usize = 250;
/// Joined parts are no larger than this, in metres. Otherwise too much of them would be
/// outside of the picture, and too many would be lit by each light that moves.
const SIZE: f32 = 24.0;

struct Joined {
    part: Part,
    /// From where it can be seen, as in `Visibility::watchers`.
    watchers: Vec<u64>,
    min: Vec3,
    max: Vec3,
}

impl Joined {
    fn triangles(&self) -> usize {
        self.part.indices.len() / 3
    }

    /// How many triangles less are hidden than joining them with another part is worth,
    /// summed up over all places from where either is seen. `None` if it isn't worth it.
    fn gain(&self, other: &Self) -> Option<usize> {
        let size = self.max.max(other.max) - self.min.min(other.min);
        let (mut here, mut there, mut both) = (0, 0, 0);
        for (a, b) in self.watchers.iter().zip(&other.watchers) {
            here += a.count_ones() as usize;
            there += b.count_ones() as usize;
            both += (a & b).count_ones() as usize;
        }
        let either = here + there - both;
        let hidden = self.triangles() * (either - here) + other.triangles() * (either - there);
        let fits = size.max_element() <= SIZE;
        let gain = (both * TRIANGLES).checked_sub(hidden);
        gain.filter(|_| fits && (both > 0 || either == 0))
    }

    fn add(&mut self, other: Self) {
        let first = self.part.vertices.len() as u32;
        self.part.vertices.extend(other.part.vertices);
        let indices = other.part.indices.into_iter();
        self.part.indices.extend(indices.map(|index| first + index));
        self.part.areas = self.part.areas.or(&other.part.areas);
        for (a, b) in self.watchers.iter_mut().zip(other.watchers) {
            *a |= b;
        }
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }
}

/// Parts that move stay as they are, and so does water. What nobody can see stays apart
/// from the rest.
pub fn join(parts: Vec<Part>, visibility: &Visibility) -> Vec<Part> {
    let mut done = Vec::new();
    let mut groups: BTreeMap<_, Vec<Joined>> = BTreeMap::new();
    for part in parts {
        if part.mover.is_some() || part.water.is_some() {
            done.push(part);
            continue;
        }
        let places = || part.vertices.iter().map(|v| Vec3::from(v.position));
        let key = (part.is_unseen(), part.texture, part.page);
        groups.entry(key).or_default().push(Joined {
            watchers: visibility.watchers(&part.areas),
            min: places().fold(Vec3::MAX, Vec3::min),
            max: places().fold(Vec3::MIN, Vec3::max),
            part,
        });
    }
    for mut group in groups.into_values() {
        group.sort_by_key(|joined| std::cmp::Reverse(joined.triangles()));
        let mut all: Vec<Joined> = Vec::new();
        for next in group {
            let gains = all.iter().enumerate();
            let gains = gains.filter_map(|(i, joined)| Some((joined.gain(&next)?, i)));
            match gains.max() {
                Some((_, i)) => all[i].add(next),
                None => all.push(next),
            }
        }
        done.extend(all.into_iter().map(|joined| joined.part));
    }
    done
}
