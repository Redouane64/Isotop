// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The light in the air, for everything that moves. A grid of probes keeps how
//! much light arrives from each side, wherever something solid is near.

use crate::layers::{STEPS, step};
use crate::solve::{Added, Lights, Sent, Solver};
use crate::workers::Workers;
use crate::{Quality, spread};
use glam::{IVec3, UVec3, Vec3};
use map_api::{Brush, MAX_COORDINATE, Map};
use render_api::MAX_LIGHT;
use std::collections::BTreeMap;
use std::f32::consts::SQRT_2;

/// Metres between probes, if that is not too many.
const SPACING: f32 = 1.0;
/// Only places this close to a surface have a probe, also above the map.
const NEAR: f32 = 2.5;
const MAX_CELLS: usize = 1 << 19;
const MAX_PROBES: usize = 1 << 16;
/// How many cells away a probe may be if none is around a place.
const SEARCH: i32 = 3;

/// The ways that the six numbers of a probe look.
pub const SIDES: [Vec3; 6] = [
    Vec3::X,
    Vec3::NEG_X,
    Vec3::Y,
    Vec3::NEG_Y,
    Vec3::Z,
    Vec3::NEG_Z,
];

/// The light on surfaces that look along each of `SIDES`, as lightmaps show it: 1
/// shows an albedo as it is.
pub type Cube = [Vec3; 6];

#[derive(Clone, Copy)]
struct Probe {
    /// For x, y and z, a bit that is set if nothing solid is between it and the
    /// next cell.
    ways: u8,
    sides: Sides,
}

#[derive(Clone, Default)]
pub struct Air {
    /// The lowest corner of the first cell. Probes are in the middle of cells.
    min: Vec3,
    spacing: f32,
    size: UVec3,
    /// For each cell, by x, then y, then z, whether it has a probe.
    open: Vec<bool>,
    probes: Vec<Probe>,
    /// Where the probe of each cell is, if it has one. Follows from `open`.
    places: Vec<u32>,
    /// For each of `Level::layers`, what it adds to some of the probes.
    added: Vec<Vec<(u32, Sides)>>,
    /// Only with layers: the sides of the probes without any of them.
    dark: Vec<Sides>,
    /// How much of each layer there is now.
    shares: Vec<f32>,
}

/// As in a lightmap, where 255 is `MAX_LIGHT`.
type Sides = [[u8; 3]; 6];

struct Effort {
    probes: usize,
    /// Rays in all directions.
    rays: usize,
    /// Rays to each lamp.
    shadow: usize,
    /// With more work than this, probes are further apart.
    work: u64,
}

impl Effort {
    fn new(quality: Quality) -> Self {
        match quality {
            Quality::Draft => Self {
                probes: MAX_PROBES / 16,
                rays: 24,
                shadow: 2,
                work: 20_000_000,
            },
            Quality::Preview => Self {
                probes: MAX_PROBES / 4,
                rays: 48,
                shadow: 4,
                work: 100_000_000,
            },
            Quality::Full => Self {
                probes: MAX_PROBES,
                rays: 128,
                shadow: 8,
                work: 1_000_000_000,
            },
        }
    }
}

impl Air {
    /// `lights` is what `Solver::solve` returned.
    pub(crate) fn new(
        map: &Map,
        solver: &Solver,
        (lights, added): (&[Option<Lights>], &Added),
        quality: Quality,
        share: f32,
        workers: &mut Workers,
    ) -> Result<Self, &'static str> {
        let bounds = map.brushes.iter().map(Brush::bounds);
        let Some((min, max)) = bounds.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else {
            workers.run(share, 0, |_, _| ())?;
            return Ok(Self::default());
        };
        let extent = max + Vec3::Z * NEAR - min;
        let effort = Effort::new(quality);
        let sent = solver.sent_at_last(lights);
        let changing = solver.added_at_last(added);
        let pixels = |cube: Cube| {
            cube.map(|light| {
                let [r, g, b, _] = crate::pixel(light);
                [r, g, b]
            })
        };
        // Even directions, in pairs so that no side gets more.
        let rays = spread::in_ball().map(|p| p.normalize_or_zero());
        let rays = rays.filter(|p| *p != Vec3::ZERO).take(effort.rays / 2);
        let rays: Vec<Vec3> = rays.flat_map(|ray| [ray, -ray]).collect();
        let probe = |place, spacing, work: &mut u64| {
            let cube = solver.around(place, &rays, effort.shadow, &sent, work);
            let sides = pixels(cube);
            let mut ways = 0;
            for (axis, side) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
                let is_free = !solver.is_blocked(place, place + side * spacing, work);
                ways |= u8::from(is_free) << axis;
            }
            Probe { ways, sides }
        };

        let mut spacing = SPACING;
        loop {
            let size = (extent / spacing).ceil().max(Vec3::ONE);
            let is_last = size == Vec3::ONE;
            if size.x * size.y * size.z > MAX_CELLS as f32 {
                spacing *= SQRT_2;
                continue;
            }
            let mut air = Self {
                min,
                spacing,
                size: size.as_uvec3(),
                ..Self::default()
            };
            let layers = workers.run(0.0, air.size.z as usize, |z, work| {
                let cells = air.layer(z as u32);
                let open = cells.map(|cell| is_open(solver, air.place(cell), work));
                open.collect::<Vec<bool>>()
            })?;
            air.open = layers.concat();
            let cells = (0..air.size.z).flat_map(|z| air.layer(z));
            let cells = cells.zip(&air.open).filter(|(_, open)| **open);
            let cells: Vec<UVec3> = cells.map(|(cell, _)| cell).collect();
            // A few of them show how much work all are.
            let mut work = 0;
            let samples = cells.iter().step_by((cells.len() / 32).max(1));
            let count = samples.len() as u64;
            samples.for_each(|&cell| {
                probe(air.place(cell), spacing, &mut work);
            });
            let is_too_much = work / count.max(1) * cells.len() as u64 > effort.work;
            if (cells.len() > effort.probes || is_too_much) && !is_last {
                spacing *= SQRT_2;
                continue;
            }
            let run = |i: usize, work: &mut u64| probe(air.place(cells[i]), spacing, work);
            air.probes = workers.run(share, cells.len(), run)?;
            if !solver.channels.is_empty() {
                let sent = Sent {
                    base: &sent,
                    added: &changing,
                };
                let found = workers.run(0.0, cells.len(), |i, work| {
                    let place = air.place(cells[i]);
                    solver.around_added(place, &rays, effort.shadow, sent, work)
                })?;
                air.added = vec![Vec::new(); solver.channels.list.len()];
                for (i, cubes) in found.into_iter().enumerate() {
                    for (channel, cube) in cubes {
                        let sides = pixels(cube);
                        if sides != Sides::default() {
                            air.added[channel].push((i as u32, sides));
                        }
                    }
                }
            }
            tracing::info!(
                probes = air.probes.len(),
                spacing,
                "kept the light in the air"
            );
            return Ok(air.with_places());
        }
    }

    /// Changes how much there is of each of `Level::layers`, from 0 to 1. Returns whether
    /// that made a difference.
    pub fn set(&mut self, shares: &[f32]) -> bool {
        let share = |layer: usize| f32::from(step(shares, layer)) / STEPS;
        let new: Vec<f32> = (0..self.added.len()).map(share).collect();
        let changed = new.iter().zip(&self.shares).enumerate();
        let changed = changed.filter(|(_, (new, old))| new != old);
        let changed: Vec<usize> = changed.map(|(i, _)| i).collect();
        self.shares = new;
        // Square roots can only be added up as light.
        let mut lights: BTreeMap<u32, Cube> = BTreeMap::new();
        for &layer in &changed {
            for (probe, _) in &self.added[layer] {
                let dark = &self.dark[*probe as usize];
                lights.entry(*probe).or_insert_with(|| light(dark));
            }
        }
        if lights.is_empty() {
            return false;
        }
        for (added, &share) in self.added.iter().zip(&self.shares) {
            for (probe, sides) in added.iter().filter(|_| share > 0.0) {
                if let Some(sum) = lights.get_mut(probe) {
                    for (sum, light) in sum.iter_mut().zip(light(sides)) {
                        *sum += light * share;
                    }
                }
            }
        }
        for (probe, light) in lights {
            self.probes[probe as usize].sides = light.map(|light| {
                let [r, g, b, _] = crate::pixel(light);
                [r, g, b]
            });
        }
        true
    }

    /// Which of `Level::layers` change each probe.
    pub(crate) fn layers_of_probes(&self) -> Vec<Vec<usize>> {
        let mut layers = vec![Vec::new(); self.probes.len()];
        for (layer, added) in self.added.iter().enumerate() {
            for (probe, _) in added {
                layers[*probe as usize].push(layer);
            }
        }
        layers
    }

    /// Every probe that `light` can use for the places in a box.
    pub(crate) fn probes_near(&self, min: Vec3, max: Vec3) -> impl Iterator<Item = usize> {
        let far = SEARCH + 1;
        let size = self.size.as_ivec3();
        let cell = |at: Vec3| {
            let cell = (at - self.min) / self.spacing - 0.5;
            // As `light` does.
            cell.clamp(
                Vec3::splat(-far as f32 - 1.0),
                size.as_vec3() + far as f32 + 1.0,
            )
        };
        let low = (cell(min).floor().as_ivec3() - far).max(IVec3::ZERO);
        let high = (cell(max).ceil().as_ivec3() + far).min(size - 1);
        let rows = (low.z..=high.z).flat_map(move |z| (low.y..=high.y).map(move |y| (y, z)));
        rows.flat_map(move |(y, z)| (low.x..=high.x).map(move |x| (z * size.y + y) * size.x + x))
            .map(|cell| cell as usize)
            .filter(|&cell| self.open[cell])
            .map(|cell| self.places[cell] as usize)
    }

    /// Fills in `places`, for everything else that is final.
    fn with_places(mut self) -> Self {
        let mut next = 0;
        let places = self.open.iter().map(|&open| {
            next += u32::from(open);
            next.wrapping_sub(1)
        });
        self.places = places.collect();
        self.shares = vec![0.0; self.added.len()];
        if !self.added.is_empty() {
            self.dark = self.probes.iter().map(|probe| probe.sides).collect();
        }
        self
    }

    fn layer(&self, z: u32) -> impl Iterator<Item = UVec3> + use<> {
        let UVec3 { x, y, .. } = self.size;
        (0..y).flat_map(move |y| (0..x).map(move |x| UVec3::new(x, y, z)))
    }

    fn place(&self, cell: UVec3) -> Vec3 {
        self.min + (cell.as_vec3() + 0.5) * self.spacing
    }

    /// The probe of a cell. `None` also for cells that do not exist.
    fn probe(&self, cell: IVec3) -> Option<&Probe> {
        let size = self.size.as_ivec3();
        if cell.cmplt(IVec3::ZERO).any() || cell.cmpge(size).any() {
            return None;
        }
        let index = ((cell.z * size.y + cell.y) * size.x + cell.x) as usize;
        self.open[index].then(|| &self.probes[self.places[index] as usize])
    }

    /// The light at a place, blended from the probes around it. Those behind a wall
    /// don't count. `None` if no probe is near.
    pub fn light(&self, at: Vec3) -> Option<Cube> {
        let at_cell = (at - self.min) / self.spacing - 0.5;
        if self.probes.is_empty() || !at_cell.is_finite() {
            return None;
        }
        // Further away, nothing is found anyway.
        let far = SEARCH as f32 + 2.0;
        let at_cell = at_cell.clamp(Vec3::splat(-far), self.size.as_vec3() + far);
        let (low, part) = (at_cell.floor().as_ivec3(), at_cell - at_cell.floor());
        // The bits of a corner say on which side it is.
        let corner = |i: usize| [0, 1, 2].map(|axis| i >> axis & 1);
        let probes: [Option<&Probe>; 8] =
            std::array::from_fn(|i| self.probe(low + IVec3::from(corner(i).map(|n| n as i32))));
        let shares: [f32; 8] = std::array::from_fn(|i| {
            let upper = corner(i).into_iter().zip(part.to_array());
            let shares = upper.map(|(n, part)| if n == 1 { part } else { 1.0 - part });
            shares.product()
        });
        let open = (0..8).filter(|&i| probes[i].is_some());
        if let Some(nearest) = open.max_by(|&a, &b| shares[a].total_cmp(&shares[b])) {
            let reached = reached(&probes, nearest);
            let (mut sum, mut all) = ([Vec3::ZERO; 6], 0.0);
            for (i, probe) in probes.iter().enumerate().filter(|(i, _)| reached[*i]) {
                for (sum, light) in sum.iter_mut().zip(probe.iter().flat_map(|p| decode(p))) {
                    *sum += light * shares[i];
                }
                all += shares[i];
            }
            if all > 0.0 {
                return Some(sum.map(|light| light / all));
            }
        }
        let around = -SEARCH..=SEARCH;
        let cells = around
            .clone()
            .flat_map(|z| around.clone().map(move |y| (y, z)));
        let cells = cells.flat_map(|(y, z)| around.clone().map(move |x| IVec3::new(x, y, z)));
        let nearest = cells.map(|cell| at_cell.round().as_ivec3() + cell);
        let nearest = nearest.filter_map(|cell| {
            let probe = self.probe(cell)?;
            Some((cell.as_vec3().distance_squared(at_cell), probe))
        });
        let nearest = nearest.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map(|(_, probe)| decode(probe))
    }

    /// Its size, lowest corner and spacing, a bit for each cell, and the probes.
    pub(crate) fn encode(&self, bytes: &mut Vec<u8>) {
        bytes.extend(self.size.to_array().iter().flat_map(|n| n.to_le_bytes()));
        let numbers = self.min.to_array().into_iter().chain([self.spacing]);
        bytes.extend(numbers.flat_map(f32::to_le_bytes));
        let bits = self.open.chunks(8);
        bytes.extend(bits.map(|bits| {
            let bits = bits.iter().enumerate();
            bits.fold(0, |byte, (i, open)| byte | u8::from(*open) << i)
        }));
        for (i, probe) in self.probes.iter().enumerate() {
            bytes.push(probe.ways);
            bytes.extend(self.dark.get(i).unwrap_or(&probe.sides).as_flattened());
        }
        for added in &self.added {
            bytes.extend((added.len() as u32).to_le_bytes());
            for (probe, sides) in added {
                bytes.extend(probe.to_le_bytes());
                bytes.extend(sides.as_flattened());
            }
        }
    }

    /// `take` returns the next bytes. It is for a level with this many layers.
    pub(crate) fn decode<'a>(
        layers: usize,
        mut take: impl FnMut(usize) -> Result<&'a [u8], String>,
    ) -> Result<Self, String> {
        let (words, _) = take(7 * 4)?.as_chunks::<4>();
        let size = UVec3::from([0, 1, 2].map(|i| u32::from_le_bytes(words[i])));
        let [x, y, z, spacing] = [3, 4, 5, 6].map(|i| f32::from_le_bytes(words[i]));
        let min = Vec3::new(x, y, z);
        let mut cells = size.to_array().into_iter().map(|n| n as usize);
        let cells = cells.try_fold(1usize, usize::checked_mul);
        let cells = cells.filter(|cells| *cells <= MAX_CELLS);
        let cells = cells.ok_or("has too much air")?;
        let is_inside = min.to_array().iter().all(|n| n.abs() <= MAX_COORDINATE);
        let is_spaced = spacing >= SPACING && spacing.is_finite();
        if !is_inside || cells > 0 && !is_spaced {
            return Err("has air in an impossible place".into());
        }
        let bits = take(cells.div_ceil(8))?;
        if (cells..bits.len() * 8).any(|i| bits[i / 8] >> (i % 8) & 1 == 1) {
            return Err("has air outside of the map".into());
        }
        let open: Vec<bool> = (0..cells)
            .map(|i| bits[i / 8] >> (i % 8) & 1 == 1)
            .collect();
        let count = open.iter().filter(|open| **open).count();
        if count > MAX_PROBES {
            return Err("has too many probes".into());
        }
        let probes = take(count * 19)?.as_chunks::<19>().0.iter();
        let probes = probes.map(|[ways, sides @ ..]| Probe {
            ways: *ways,
            sides: read_sides(sides),
        });
        let probes: Vec<Probe> = probes.collect();
        let mut added = Vec::new();
        for _ in 0..layers {
            let count = take(4)?.first_chunk().map_or(0, |b| u32::from_le_bytes(*b));
            if count as usize > probes.len() {
                return Err("adds light to too many probes".into());
            }
            let list = take(count as usize * 22)?.as_chunks::<22>().0.iter();
            let list = list.map(|[a, b, c, d, sides @ ..]| {
                (u32::from_le_bytes([*a, *b, *c, *d]), read_sides(sides))
            });
            let list: Vec<(u32, Sides)> = list.collect();
            let is_sorted = list.is_sorted_by(|a, b| a.0 < b.0);
            if !is_sorted
                || list
                    .last()
                    .is_some_and(|(i, _)| *i as usize >= probes.len())
            {
                return Err("adds light to a probe that does not exist".into());
            }
            added.push(list);
        }
        let air = Self {
            min,
            spacing,
            size,
            open,
            probes,
            added,
            ..Self::default()
        };
        Ok(air.with_places())
    }
}

fn read_sides(bytes: &[u8; 18]) -> Sides {
    std::array::from_fn(|i| [0, 1, 2].map(|color| bytes[i * 3 + color]))
}

/// As linear light.
fn light(sides: &Sides) -> Cube {
    sides.map(|side| {
        let root = Vec3::from(side.map(f32::from)) / 255.0 * MAX_LIGHT;
        root * root
    })
}

fn decode(probe: &Probe) -> Cube {
    probe
        .sides
        .map(|side| Vec3::from(side.map(f32::from)) / 255.0 * MAX_LIGHT)
}

/// Which of eight probes around a place can be reached from one of them, along the
/// edges of the cube that they make.
fn reached(probes: &[Option<&Probe>; 8], from: usize) -> [bool; 8] {
    let mut reached = [false; 8];
    let mut waiting = vec![from];
    while let Some(i) = waiting.pop() {
        if std::mem::replace(&mut reached[i], true) {
            continue;
        }
        for axis in 0..3 {
            let next = i ^ 1 << axis;
            let lower = probes[i.min(next)].filter(|probe| probe.ways >> axis & 1 == 1);
            if lower.is_some() && probes[next].is_some() {
                waiting.push(next);
            }
        }
    }
    reached
}

/// Whether a place is not in a shape, but close to one.
fn is_open(solver: &Solver, place: Vec3, work: &mut u64) -> bool {
    !solver.is_blocked(place, place, work)
        && (SIDES.iter()).any(|side| solver.is_blocked(place, place + side * NEAR, work))
}
