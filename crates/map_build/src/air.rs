// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The light in the air, for everything that moves. A grid of probes keeps how
//! much light arrives from each side, wherever something solid is near.

use crate::rays::Rays;
use crate::solve::{Lights, Solver};
use crate::workers::Workers;
use crate::{Quality, spread};
use glam::{IVec3, UVec3, Vec3};
use map_api::{Brush, MAX_COORDINATE, Map};
use map_visibility::{Areas, Visibility};
use render_api::MAX_LIGHT;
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

/// As in a lightmap, where 255 is `MAX_LIGHT`.
type Probe = [[u8; 3]; 6];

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
}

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
        lights: &[Option<Lights>],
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
        // Even directions, in pairs so that no side gets more.
        let rays = spread::in_ball().map(|p| p.normalize_or_zero());
        let rays = rays.filter(|p| *p != Vec3::ZERO).take(effort.rays / 2);
        let rays: Vec<Vec3> = rays.flat_map(|ray| [ray, -ray]).collect();
        let probe = |place, work: &mut u64| {
            let cube = solver.around(place, &rays, effort.shadow, &sent, work);
            cube.map(|light| {
                let [r, g, b, _] = crate::pixel(light);
                [r, g, b]
            })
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
                let open = cells.map(|cell| is_open(solver.solid(), air.place(cell), work));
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
                probe(air.place(cell), &mut work);
            });
            let is_too_much = work / count.max(1) * cells.len() as u64 > effort.work;
            if (cells.len() > effort.probes || is_too_much) && !is_last {
                spacing *= SQRT_2;
                continue;
            }
            let run = |i: usize, work: &mut u64| probe(air.place(cells[i]), work);
            air.probes = workers.run(share, cells.len(), run)?;
            tracing::info!(
                probes = air.probes.len(),
                spacing,
                "kept the light in the air"
            );
            return Ok(air.with_places());
        }
    }

    /// Fills in `places`, for everything else that is final.
    fn with_places(mut self) -> Self {
        let mut next = 0;
        let places = self.open.iter().map(|&open| {
            next += u32::from(open);
            next.wrapping_sub(1)
        });
        self.places = places.collect();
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

    /// The light at a place, blended from the probes around it. Those in areas
    /// that can't be seen from there don't count, because a wall is in between.
    /// `None` if no probe is near.
    pub fn light(&self, at: Vec3, visibility: Option<&Visibility>) -> Option<Cube> {
        let at_cell = (at - self.min) / self.spacing - 0.5;
        if self.probes.is_empty() || !at_cell.is_finite() {
            return None;
        }
        // Further away, nothing is found anyway.
        let at_cell = at_cell.clamp(
            Vec3::splat(-1.0 - SEARCH as f32),
            self.size.as_vec3() + SEARCH as f32,
        );
        let (low, part) = (at_cell.floor().as_ivec3(), at_cell - at_cell.floor());
        let seen: Option<&Areas> = visibility.and_then(|v| Some(v.visible(v.area(at)?)));
        let is_seen = |cell: IVec3| {
            let (Some(seen), Some(visibility)) = (seen, visibility) else {
                return true;
            };
            let area = visibility.area(self.place(cell.as_uvec3()));
            area.is_none_or(|area| seen.has(area))
        };
        let corners = (0..8).map(|i| IVec3::new(i & 1, i >> 1 & 1, i >> 2));
        let corners = corners.filter_map(|corner| {
            let share = |axis: usize| match corner[axis] {
                0 => 1.0 - part[axis],
                _ => part[axis],
            };
            let probe = self.probe(low + corner)?;
            Some((low + corner, probe, share(0) * share(1) * share(2)))
        });
        let mut sum = [Vec3::ZERO; 6];
        let mut all = 0.0;
        for (_, probe, share) in corners.filter(|(cell, _, share)| *share > 0.0 && is_seen(*cell)) {
            for (sum, light) in sum.iter_mut().zip(decode(probe)) {
                *sum += light * share;
            }
            all += share;
        }
        if all > 0.0 {
            return Some(sum.map(|light| light / all));
        }
        let around = -SEARCH..=SEARCH;
        let cells = around
            .clone()
            .flat_map(|z| around.clone().map(move |y| (y, z)));
        let cells = cells.flat_map(|(y, z)| around.clone().map(move |x| IVec3::new(x, y, z)));
        let nearest = cells.map(|cell| at_cell.round().as_ivec3() + cell);
        let nearest = nearest.filter_map(|cell| {
            let probe = self.probe(cell)?;
            // Any is better than none, but one that is seen is better.
            let far = cell.as_vec3().distance_squared(at_cell);
            Some((!is_seen(cell), far, probe))
        });
        let nearest = nearest.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        nearest.map(|(.., probe)| decode(probe))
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
        bytes.extend(self.probes.as_flattened().as_flattened());
    }

    /// `take` returns the next bytes.
    pub(crate) fn decode<'a>(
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
        let open: Vec<bool> = (0..cells)
            .map(|i| bits[i / 8] >> (i % 8) & 1 == 1)
            .collect();
        let count = open.iter().filter(|open| **open).count();
        if count > MAX_PROBES {
            return Err("has too many probes".into());
        }
        let probes = take(count * size_of::<Probe>())?;
        let probes = probes.as_chunks::<3>().0.as_chunks::<6>().0.to_vec();
        let air = Self {
            min,
            spacing,
            size,
            open,
            probes,
            places: Vec::new(),
        };
        Ok(air.with_places())
    }
}

fn decode(probe: &Probe) -> Cube {
    probe.map(|side| Vec3::from(side.map(f32::from)) / 255.0 * MAX_LIGHT)
}

/// Whether a place is not in a shape, but close to one.
fn is_open(solid: &Rays, place: Vec3, work: &mut u64) -> bool {
    !solid.has(place, work)
        && (SIDES.iter()).any(|side| solid.is_blocked(place, place + side * NEAR, work))
}
