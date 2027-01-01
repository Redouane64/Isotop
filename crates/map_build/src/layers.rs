// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Light that can change while the game runs. It adds up, so that of each switched lamp,
//! and what comes through each opened door, is kept by itself and mixed in as needed.

use crate::{Air, PAGE_SIZE};
use glam::{UVec2, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// Light that only some of the lamps give, or that only arrives once something is out of
/// the way.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The lamps that give it, as a position in `Map::switched`. `None` for all light that
    /// can't be switched.
    pub lamp: Option<usize>,
    /// What blocks it where the map puts it, as an index into `Map::movers`. `None` for
    /// light that nothing blocks that can move.
    pub blocker: Option<usize>,
    pub patches: Vec<Patch>,
}

/// A part of a lightmap page that a layer makes brighter.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// Index into `Level::pages`.
    pub page: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    /// Red, green and blue of each pixel, row by row, as in the pages: the square root of
    /// the light, where 255 is `MAX_LIGHT`. Patches of several layers either have the same
    /// place and size, or don't overlap.
    pub rgb: Vec<u8>,
}

/// A share of a layer is one of so many steps, so that a door that moves slowly doesn't
/// change the light in every frame.
pub const STEPS: f32 = 64.0;

/// Nothing for a share that is missing or not a number.
pub(crate) fn step(shares: &[f32], layer: usize) -> u8 {
    let share = shares.get(layer).copied().unwrap_or_default();
    (share.clamp(0.0, 1.0) * STEPS).round() as u8
}

/// Adds layers to the lightmaps of a level.
pub struct Mixer {
    pages: Vec<Vec<u8>>,
    places: Vec<Place>,
    /// Those of each layer now.
    steps: Vec<u8>,
    /// For each layer, whether the last shares made a difference.
    changed: Vec<bool>,
}

/// A part of a page, with all layers that change it.
struct Place {
    page: usize,
    x: u32,
    y: u32,
    width: u32,
    /// Its colors without any layer.
    base: Vec<u8>,
    /// Each with its position in `Level::layers`.
    layers: Vec<(usize, Vec<u8>)>,
}

/// Rows of a lightmap that changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    /// Index into `Level::pages`.
    pub page: usize,
    pub rows: Range<u32>,
}

impl Mixer {
    /// From `Level::pages` and `Level::layers`. At first, no layer is there. `None` if the
    /// level has none, because its pages then never change.
    pub fn new(pages: &[Vec<u8>], layers: &[Layer]) -> Option<Self> {
        if layers.is_empty() {
            return None;
        }
        let mut places = BTreeMap::new();
        for (index, layer) in layers.iter().enumerate() {
            for patch in &layer.patches {
                let key = (patch.page, patch.y, patch.x);
                let place = places
                    .entry(key)
                    .or_insert_with(|| Place::new(patch, pages));
                place.layers.push((index, patch.rgb.clone()));
            }
        }
        Some(Self {
            pages: pages.to_vec(),
            places: places.into_values().collect(),
            steps: vec![0; layers.len()],
            changed: vec![false; layers.len()],
        })
    }

    /// Takes one share for each layer, from 0 to 1. Those that are missing are 0. Returns what
    /// changed, page by page from the top.
    pub fn set(&mut self, shares: &[f32]) -> Vec<Rows> {
        let steps = (0..self.steps.len()).map(|layer| step(shares, layer));
        let steps: Vec<u8> = steps.collect();
        let both = steps.iter().zip(&self.steps);
        self.changed = both.map(|(new, old)| new != old).collect();
        self.steps = steps;
        let mut changed: Vec<Rows> = Vec::new();
        let mut light = Vec::new();
        for place in &self.places {
            let mut layers = place.layers.iter();
            if !layers.any(|(layer, _)| self.changed[*layer]) {
                continue;
            }
            place.mix(&self.steps, &mut light, &mut self.pages[place.page]);
            let rows = place.y..place.y + place.height();
            match changed.last_mut() {
                // The places come in order.
                Some(last) if last.page == place.page && last.rows.end >= rows.start => {
                    last.rows.end = last.rows.end.max(rows.end);
                }
                _ => changed.push(Rows {
                    page: place.page,
                    rows,
                }),
            }
        }
        changed
    }

    /// Whether the last shares made a difference for a layer.
    pub fn has_changed(&self, layer: usize) -> bool {
        self.changed.get(layer) == Some(&true)
    }

    /// The lightmaps as they are now.
    pub fn pages(&self) -> &[Vec<u8>] {
        &self.pages
    }
}

/// How many pixels of a lightmap wide and high the squares are that `Reach` tells apart.
const SQUARE: u32 = 8;

/// Finds out which layers can change the light somewhere, so that nothing else has to be
/// looked at again when they do. It can name a layer too many, but never leaves one out.
pub struct Reach<'a> {
    air: &'a Air,
    /// For each probe of the air.
    probes: Vec<Vec<usize>>,
    /// For each square of each page, row by row.
    squares: Vec<Vec<usize>>,
}

impl<'a> Reach<'a> {
    const SQUARES: u32 = PAGE_SIZE.div_ceil(SQUARE);

    /// From `Level::pages`, `Level::layers` and `Level::air`.
    pub fn new(pages: &[Vec<u8>], layers: &[Layer], air: &'a Air) -> Self {
        let squares = pages.len() * (Self::SQUARES * Self::SQUARES) as usize;
        let mut squares = vec![Vec::new(); squares];
        for (index, layer) in layers.iter().enumerate() {
            for patch in layer.patches.iter().filter(|patch| patch.width > 0) {
                let height = patch.rgb.len() as u32 / 3 / patch.width;
                let min = UVec2::new(patch.x, patch.y);
                let max = min + UVec2::new(patch.width, height);
                for square in Self::squares(patch.page, min, max.saturating_sub(UVec2::ONE)) {
                    let square: &mut Vec<usize> = &mut squares[square];
                    if square.last() != Some(&index) {
                        square.push(index);
                    }
                }
            }
        }
        Self {
            air,
            probes: air.layers_of_probes(),
            squares,
        }
    }

    /// Those with a pixel from `min` to `max`, both included.
    fn squares(page: usize, min: UVec2, max: UVec2) -> impl Iterator<Item = usize> {
        let last = UVec2::splat(Self::SQUARES - 1);
        let (min, max) = ((min / SQUARE).min(last), (max / SQUARE).min(last));
        let first = page * (Self::SQUARES * Self::SQUARES) as usize;
        let rows = min.y..=max.y;
        rows.flat_map(move |y| (min.x..=max.x).map(move |x| (y * Self::SQUARES + x) as usize))
            .map(move |square| first + square)
    }

    /// The layers that change a lightmap between two places of it, or `Air::light` between two
    /// places of the map.
    pub fn layers(
        &self,
        page: usize,
        (low, high): (Vec2, Vec2),
        (min, max): (Vec3, Vec3),
    ) -> Vec<usize> {
        // Light is blended from the pixels around a place.
        let pixel = |uv: Vec2, more: f32| (uv * PAGE_SIZE as f32 + more).max(Vec2::ZERO).as_uvec2();
        let squares = Self::squares(page, pixel(low, -1.5), pixel(high, 1.5));
        let squares = squares.filter_map(|square| self.squares.get(square));
        let probes = self.air.probes_near(min, max);
        let probes = probes.map(|probe| &self.probes[probe]);
        let all: BTreeSet<usize> = squares.chain(probes).flatten().copied().collect();
        all.into_iter().collect()
    }
}

impl Place {
    fn new(patch: &Patch, pages: &[Vec<u8>]) -> Self {
        let mut place = Self {
            page: patch.page,
            x: patch.x,
            y: patch.y,
            width: patch.width,
            base: patch.rgb.clone(),
            layers: Vec::new(),
        };
        let width = place.width as usize;
        for (i, colors) in place.base.chunks_exact_mut(width * 3).enumerate() {
            let start = ((patch.y as usize + i) * PAGE_SIZE as usize + patch.x as usize) * 4;
            let pixels = pages[patch.page][start..start + width * 4]
                .as_chunks::<4>()
                .0;
            for (color, pixel) in colors.as_chunks_mut::<3>().0.iter_mut().zip(pixels) {
                color.copy_from_slice(&pixel[..3]);
            }
        }
        place
    }

    fn height(&self) -> u32 {
        self.base.len() as u32 / 3 / self.width
    }

    /// `light` is only there to use its memory again.
    fn mix(&self, steps: &[u8], light: &mut Vec<f32>, page: &mut [u8]) {
        let square = |&color: &u8| f32::from(color) * f32::from(color);
        light.clear();
        light.extend(self.base.iter().map(square));
        for (layer, rgb) in self.layers.iter().filter(|(layer, _)| steps[*layer] > 0) {
            let share = f32::from(steps[*layer]) / STEPS;
            for (sum, color) in light.iter_mut().zip(rgb) {
                *sum += square(color) * share;
            }
        }
        let width = self.width as usize;
        for (i, light) in light.chunks_exact(width * 3).enumerate() {
            let start = ((self.y as usize + i) * PAGE_SIZE as usize + self.x as usize) * 4;
            let pixels = page[start..start + width * 4].as_chunks_mut::<4>().0;
            for (pixel, &[r, g, b]) in pixels.iter_mut().zip(light.as_chunks::<3>().0) {
                // Light that is too strong keeps its color, as in `pixel`.
                let most = r.max(g).max(b).max(255.0 * 255.0);
                let scale = 255.0 / most.sqrt();
                let color = |light: f32| (light.sqrt() * scale + 0.5) as u8;
                *pixel = [color(r), color(g), color(b), 255];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use render_api::MAX_LIGHT;
    use std::time::Instant;

    const SIZE: usize = PAGE_SIZE as usize;

    /// Different colors everywhere.
    fn page(seed: usize) -> Vec<u8> {
        let pixels = (0..SIZE * SIZE).map(|i| [i * 7 + seed, i / 11 + seed, i * i / 5]);
        pixels
            .flat_map(|[r, g, b]| [r as u8, g as u8, b as u8, 255])
            .collect()
    }

    fn patch(page: usize, [x, y, width, height]: [u32; 4], seed: u32) -> Patch {
        let colors = 0..width * height * 3;
        Patch {
            page,
            x,
            y,
            width,
            rgb: colors.map(|i| (i * 31 + i / 7 + seed) as u8).collect(),
        }
    }

    fn layer(patches: Vec<Patch>) -> Layer {
        Layer {
            lamp: None,
            blocker: None,
            patches,
        }
    }

    fn at(page: &[u8], x: u32, y: u32) -> [u8; 4] {
        let start = (y * PAGE_SIZE + x) as usize * 4;
        *page[start..].first_chunk().unwrap()
    }

    #[test]
    fn light_adds_up_as_if_it_was_baked_together() {
        let area = [5, 9, 40, 30];
        let (pages, first, second) = ([page(0)], patch(0, area, 3), patch(0, area, 90));
        let layers = [layer(vec![first.clone()]), layer(vec![second.clone()])];
        let mut mixer = Mixer::new(&pages, &layers).unwrap();
        for shares in [[1.0, 0.0], [0.5, 1.0], [0.25, 0.75]] {
            mixer.set(&shares);
            for (x, y) in (0..60).flat_map(|x| (0..60).map(move |y| (x, y))) {
                let (base, now) = (at(&pages[0], x, y), at(&mixer.pages()[0], x, y));
                let is_inside = (5..45).contains(&x) && (9..39).contains(&y);
                if !is_inside {
                    assert_eq!(now, base);
                    continue;
                }
                let light = |[r, g, b]: [u8; 3]| {
                    let root = Vec3::from([r, g, b].map(f32::from)) / 255.0 * MAX_LIGHT;
                    root * root
                };
                let start = ((y - 9) * 40 + x - 5) as usize * 3;
                let of = |patch: &Patch| light(*patch.rgb[start..].first_chunk().unwrap());
                let sum = light(*base.first_chunk().unwrap())
                    + of(&first) * shares[0]
                    + of(&second) * shares[1];
                let expected = crate::pixel(sum);
                let is_close = now.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1);
                assert!(is_close, "{now:?} {expected:?}");
            }
        }
        // Back to what it was, to the bit.
        mixer.set(&[0.0, 0.0]);
        assert!(mixer.pages() == pages);
    }

    #[test]
    fn only_what_changed_is_mixed_again() {
        let layers = [
            layer(vec![patch(0, [0, 0, 8, 10], 1), patch(1, [0, 50, 8, 4], 1)]),
            layer(vec![patch(0, [0, 0, 8, 10], 2)]),
            layer(vec![
                patch(0, [20, 5, 8, 9], 3),
                patch(0, [20, 400, 8, 9], 3),
            ]),
        ];
        let mut mixer = Mixer::new(&[page(1), page(2)], &layers).unwrap();
        let rows = |page, rows| Rows { page, rows };
        assert_eq!(mixer.set(&[0.0; 3]), []);
        assert_eq!(
            mixer.set(&[1.0, 0.0, 0.0]),
            [rows(0, 0..10), rows(1, 50..54)]
        );
        // Too little to see.
        assert_eq!(mixer.set(&[0.999, 0.0, 0.001]), []);
        assert_eq!(mixer.set(&[1.0, 0.5, 0.0]), [rows(0, 0..10)]);
        assert_eq!(
            mixer.set(&[1.0, 0.0, 1.0]),
            [rows(0, 0..14), rows(0, 400..409)]
        );
    }

    #[test]
    fn impossible_shares_count_as_the_nearest_possible_ones() {
        let layers = [1, 2].map(|seed| layer(vec![patch(0, [0, 0, 8, 10], seed)]));
        let mut mixer = Mixer::new(&[page(1)], &layers).unwrap();
        mixer.set(&[1.0, 0.0]);
        let whole = mixer.pages().to_vec();
        for same in [&[1.0][..], &[7.0, -1.0], &[f32::INFINITY, f32::NAN, 1.0]] {
            assert_eq!(mixer.set(same), []);
            assert!(mixer.pages() == whole);
        }
        mixer.set(&[]);
        assert!(mixer.pages() == [page(1)]);
    }

    #[test]
    fn whatever_a_lamp_changes_is_in_its_reach() {
        // A lamp in the first of three rooms, which lights the second a little.
        let map = b"isotope-map 1
spawn at 0 0 0
ambient 20 20 20
light at 0 0 2 brightness 3 radius 7 entity lamp
entity lamp name lamp
box min -3 -3 -0.5 max 23 3 0 texture a
box min -3 -3 3 max 23 3 3.5 texture a
box min -3.5 -3 0 max -3 3 3 texture a
box min 23 -3 0 max 23.5 3 3 texture a
box min -3 -3.5 0 max 23 -3 3 texture a
box min -3 3 0 max 23 3.5 3 texture a
box min 3 -3 0 max 3.5 1 3 texture a
box min 12 -3 0 max 12.5 3 3 texture a";
        let map = map_text::parse(map).unwrap();
        let settings = crate::Settings::new(crate::Quality::Preview);
        let level = crate::build(&map, &[], settings).unwrap();
        let mut lit = level.air.clone();
        assert!(lit.set(&[1.0]));
        let mut mixer = Mixer::new(&level.pages, &level.layers).unwrap();
        mixer.set(&[1.0]);
        let reach = Reach::new(&level.pages, &level.layers, &level.air);
        let nowhere = (Vec3::splat(1e4), Vec3::splat(1e4));
        let (mut changed, mut untouched) = (0, 0);
        for i in 0..4000 {
            let at = [0.755, 0.57, 0.43].map(|step| (i as f32 * step).fract());
            let at = Vec3::new(-4.0, -4.0, -1.0) + Vec3::from(at) * Vec3::new(28.0, 8.0, 5.0);
            // A page without patches.
            let found = reach.layers(level.pages.len(), (Vec2::ZERO, Vec2::ZERO), (at, at));
            if level.air.light(at) != lit.light(at) {
                assert_eq!(found, [0], "{at}");
                changed += 1;
            }
            untouched += usize::from(found.is_empty());
        }
        assert!(changed > 500 && untouched > 500, "{changed} {untouched}");
        for (page, (dark, lit)) in level.pages.iter().zip(mixer.pages()).enumerate() {
            let pixels = dark.as_chunks::<4>().0.iter().zip(lit.as_chunks::<4>().0);
            for (i, _) in pixels.enumerate().filter(|(_, (dark, lit))| dark != lit) {
                let at = UVec2::new(i as u32 % PAGE_SIZE, i as u32 / PAGE_SIZE);
                // A place whose light is blended from this pixel and others.
                for away in [-0.9, 0.9] {
                    let uv = (at.as_vec2() + 0.5 + away) / PAGE_SIZE as f32;
                    assert_eq!(reach.layers(page, (uv, uv), nowhere), [0], "{at}");
                }
            }
        }
    }

    #[test]
    fn without_layers_there_is_nothing_to_mix() {
        assert!(Mixer::new(&[page(0)], &[]).is_none());
    }

    /// Run it with `--release`.
    #[test]
    #[ignore = "only shows a time"]
    fn time_of_a_whole_page() {
        let whole = |seed| layer(vec![patch(0, [0, 0, PAGE_SIZE, PAGE_SIZE], seed)]);
        let mut mixer = Mixer::new(&[page(0)], &[whole(1), whole(2)]).unwrap();
        let start = Instant::now();
        for i in 0..100 {
            mixer.set(&[1.0, (i % 2) as f32]);
        }
        println!("{:?}", start.elapsed() / 100);
    }
}
