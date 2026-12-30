// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes maps of several kinds by chance, always the same for the same number.

use glam::{Vec2, Vec3};
use map_api::Map;
use std::fmt::Write;

/// Steele and others' SplitMix64.
pub struct Chance(pub u64);

impl Chance {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut n = self.0;
        n = (n ^ n >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ n >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        n ^ n >> 31
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * (self.next() >> 40) as f32 / (1 << 24) as f32
    }

    pub fn one_in(&mut self, n: u64) -> bool {
        self.next().is_multiple_of(n)
    }

    pub fn point(&mut self, min: Vec3, max: Vec3) -> Vec3 {
        let mut n = || self.between(0.0, 1.0);
        min + (max - min) * Vec3::new(n(), n(), n())
    }
}

struct Maker {
    chance: Chance,
    /// In degrees, for the whole map.
    turn: f32,
    text: String,
}

pub const KINDS: [&str; 6] = ["grid", "turned", "scattered", "floors", "clutter", "thin"];

pub fn make(kind: &str, seed: u64) -> Map {
    let mut maker = Maker {
        chance: Chance(seed),
        turn: 0.0,
        text: "isotope-map 1\nambient 90 90 90\n".into(),
    };
    match kind {
        "grid" => maker.grid(0.0, 0.5),
        "thin" => maker.grid(0.0, 0.06),
        "turned" => {
            maker.turn = maker.chance.between(-60.0, 60.0);
            maker.grid(0.0, 0.4);
        }
        "scattered" => maker.scattered(),
        "floors" => {
            maker.grid(0.0, 0.3);
            maker.grid(4.0, 0.3);
        }
        "clutter" => maker.clutter(),
        _ => panic!("there is no such kind"),
    }
    maker.doors();
    maker.pools();
    map_text::parse(maker.text.as_bytes()).unwrap()
}

impl Maker {
    fn place(&self, p: Vec2) -> Vec2 {
        Vec2::from_angle(self.turn.to_radians()).rotate(p)
    }

    fn add(&mut self, what: &str, min: Vec3, max: Vec3, more: &str) {
        let middle = (min + max) / 2.0;
        let moved = self.place(middle.truncate()).extend(middle.z) - middle;
        let (a, b) = (min + moved, max + moved);
        let textures = ["bricks", "concrete", "metal", "planks", "tiles", "glass"];
        // Glass is rare.
        let texture = textures[(self.chance.next() % 26 / 5) as usize];
        let turn = self.turn;
        writeln!(
            self.text,
            "{what} min {} {} {} max {} {} {} texture {texture} turn {turn} {more}",
            a.x, a.y, a.z, b.x, b.y, b.z
        )
        .unwrap();
    }

    fn block(&mut self, min: [f32; 3], max: [f32; 3]) {
        self.add("box", min.into(), max.into(), "");
    }

    fn spawn(&mut self, x: f32, y: f32, z: f32) {
        let p = self.place(Vec2::new(x, y));
        writeln!(self.text, "spawn at {} {} {z}", p.x, p.y).unwrap();
    }

    /// A wall along x or y with a hole at a random place, unless it has none.
    fn wall(&mut self, along_x: bool, [x, y, z]: [f32; 3], [w, d, h]: [f32; 3], hole: bool) {
        let length = if along_x { w } else { d };
        let mut piece = |from: f32, to: f32, low: f32, high: f32| {
            if to - from < 0.01 || high - low < 0.01 {
                return;
            }
            let (min, max) = match along_x {
                true => ([x + from, y, z + low], [x + to, y + d, z + high]),
                false => ([x, y + from, z + low], [x + w, y + to, z + high]),
            };
            self.block(min, max);
        };
        if !hole {
            return piece(0.0, length, 0.0, h);
        }
        // `piece` borrows the chance too.
        let seed = (x * 77.0 + y * 1313.0 + z * 7.0) as i64 as u64;
        let mut chance = Chance(seed);
        let width = chance.between(0.3, 1.8);
        let start = chance.between(0.5, length - 2.4);
        let low = if chance.one_in(4) { 1.0 } else { 0.0 };
        let high = chance.between(1.9, h);
        piece(0.0, start, 0.0, h);
        piece(start + width, length, 0.0, h);
        piece(start, start + width, high, h);
        piece(start, start + width, 0.0, low);
    }

    /// Rooms that share their walls. The slab above has holes.
    fn grid(&mut self, base: f32, thick: f32) {
        let (columns, rows) = (2 + self.chance.next() % 3, 2 + self.chance.next() % 3);
        let (size_x, size_y) = (self.chance.between(5., 9.), self.chance.between(5., 9.));
        let height = 4.0 - thick;
        let t = thick;
        let (width, depth) = (columns as f32 * size_x, rows as f32 * size_y);
        self.block([0.0, 0.0, base - t], [width + t, depth + t, base]);
        for i in 0..=columns {
            for j in 0..rows {
                let at = [i as f32 * size_x, j as f32 * size_y, base];
                let hole = i > 0 && i < columns && !self.chance.one_in(4);
                self.wall(false, at, [t, size_y + t, height], hole);
            }
        }
        for j in 0..=rows {
            for i in 0..columns {
                let at = [i as f32 * size_x, j as f32 * size_y, base];
                let hole = j > 0 && j < rows && !self.chance.one_in(4);
                self.wall(true, at, [size_x + t, t, height], hole);
            }
        }
        for i in 0..columns {
            for j in 0..rows {
                let (x, y) = (i as f32 * size_x + t, j as f32 * size_y + t);
                self.spawn(x + 0.6, y + 0.6, base);
                let (right, back) = (x + size_x, y + size_y);
                let top = base + height;
                if self.chance.one_in(30) {
                    // Only half of the ceiling.
                    self.block([x - t, y - t, top], [x + size_x / 2.0, back, top + t]);
                } else {
                    self.block([x - t, y - t, top], [right, back, top + t]);
                }
                self.furnish([x, y, base], [right - t, back - t, top]);
            }
        }
    }

    fn furnish(&mut self, min: [f32; 3], max: [f32; 3]) {
        for _ in 0..self.chance.next() % 4 {
            let low = self.chance.point(min.into(), max.into());
            let size = self.chance.point(Vec3::splat(0.1), Vec3::splat(3.0));
            let high = (low + size).min(max.into());
            if (high - low).min_element() < 0.05 {
                continue;
            }
            match self.chance.one_in(3) {
                true => self.add("wedge", low, high, "rises +x"),
                false => self.add("box", low, high, ""),
            }
        }
    }

    /// Rooms with walls of their own, corridors between them, and nothing in the
    /// space around them.
    fn scattered(&mut self) {
        let count = 3 + self.chance.next() % 6;
        let mut left = 0.0;
        // Where the corridor from the room before arrives.
        let mut arrives = None;
        for i in 0..count {
            let half = Vec2::new(self.chance.between(2., 5.), self.chance.between(2., 5.));
            let height = self.chance.between(2.5, 5.0);
            let shift = self.chance.between(1.0 - half.y, half.y - 1.0);
            let at = Vec2::new(left + half.x, arrives.unwrap_or(0.0) + shift);
            let leaves = at.y + self.chance.between(1.0 - half.y, half.y - 1.0);
            let leaves = (i + 1 < count).then_some(leaves);
            let (low, high) = (at - half, at + half);
            let (floor, top) = (-0.5, height + 0.5);
            self.block([low.x, low.y, floor], [high.x, high.y, 0.0]);
            self.block([low.x, low.y, height], [high.x, high.y, top]);
            for (x, door) in [(low.x, arrives), (high.x, leaves)] {
                let (a, b) = (x - 0.25, x + 0.25);
                let Some(y) = door else {
                    self.block([a, low.y, floor], [b, high.y, top]);
                    continue;
                };
                self.block([a, low.y, floor], [b, y - 0.6, top]);
                self.block([a, y + 0.6, floor], [b, high.y, top]);
                self.block([a, y - 0.6, 2.2], [b, y + 0.6, top]);
            }
            for y in [low.y, high.y] {
                self.block([low.x, y - 0.25, floor], [high.x, y + 0.25, top]);
            }
            self.spawn(at.x, at.y, 0.0);
            self.furnish(
                [low.x + 0.3, low.y + 0.3, 0.0],
                [high.x - 0.3, high.y - 0.3, height],
            );
            left = high.x + self.chance.between(1.0, 9.0);
            if let Some(y) = leaves {
                // It goes into both rooms' walls.
                let (from, to) = (high.x - 0.25, left + 0.25);
                self.block([from, y - 0.6, floor], [to, y + 0.6, 0.0]);
                self.block([from, y - 0.6, 2.2], [to, y + 0.6, 2.7]);
                self.block([from, y - 0.9, floor], [to, y - 0.6, 2.7]);
                self.block([from, y + 0.6, floor], [to, y + 0.9, 2.7]);
            }
            arrives = leaves;
        }
    }

    /// Shapes that can move, near the spawns. Some are in walls or in others.
    fn doors(&mut self) {
        let map = map_text::parse(self.text.as_bytes()).unwrap();
        for i in 0..4 {
            let spawn = map.spawns[self.chance.next() as usize % map.spawns.len()];
            let reach = Vec3::new(4.0, 4.0, 1.0);
            let low = spawn.position + self.chance.point(-reach, reach);
            let high = low + self.chance.point(Vec3::splat(0.1), Vec3::splat(2.0));
            writeln!(
                self.text,
                "entity door name door{i}
                box min {} {} {} max {} {} {} texture metal entity door{i}",
                low.x, low.y, low.z, high.x, high.y, high.z
            )
            .unwrap();
        }
    }

    /// Water around the spawns. Some of it is in walls, or reaches out of the map.
    fn pools(&mut self) {
        let map = map_text::parse(self.text.as_bytes()).unwrap();
        for _ in 0..3 {
            let spawn = map.spawns[self.chance.next() as usize % map.spawns.len()];
            let low = self.chance.point(Vec3::new(-9.0, -9.0, -1.0), Vec3::ZERO);
            let high = self
                .chance
                .point(Vec3::splat(0.2), Vec3::new(9.0, 9.0, 2.5));
            let (low, high) = (spawn.position + low, spawn.position + high);
            writeln!(
                self.text,
                "water min {} {} {} max {} {} {} texture tiles",
                low.x, low.y, low.z, high.x, high.y, high.z
            )
            .unwrap();
        }
    }

    /// Shapes at every angle, with nothing around them.
    fn clutter(&mut self) {
        self.block([-15.0, -15.0, -0.5], [15.0, 15.0, 0.0]);
        self.spawn(14.5, 14.5, 0.0);
        for _ in 0..20 + self.chance.next() % 60 {
            let reach = Vec3::new(14.0, 14.0, 4.0);
            let low = self.chance.point(-reach * Vec3::new(1., 1., 0.), reach);
            let size = self.chance.point(Vec3::splat(0.05), Vec3::new(9., 9., 5.));
            self.turn = self.chance.between(-90.0, 90.0);
            let size = match self.chance.next() % 3 {
                0 => size.with_x(0.3),
                1 => size.with_y(0.1),
                _ => size,
            };
            match self.chance.one_in(4) {
                true => self.add("wedge", low, low + size, "rises -y"),
                false => self.add("box", low, low + size, ""),
            }
        }
    }
}
