// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns a map into what a renderer draws: triangles, and lightmaps that hold
//! how much light reaches every spot, shadows and bounced light included. It also
//! keeps which parts can be seen from where.
//!
//! Doors and other shapes that move keep the light of the place where the map
//! puts them. They cast no shadows, because those could not move along, unless the
//! map asks for it. For what is somewhere else now, there is the light in the air.
//!
//! The light of lamps that can be switched, and the light that shapes with a shadow
//! hold back, is kept apart in layers. `Mixer` adds as much of each as there is now.
//!
//! Models that the map places and that never move cast shadows, but get no
//! lightmaps. The light in the air is for them too.
//!
//! The same map gives the same result on every computer, with any number of
//! threads. So nothing here may use functions such as `f32::sin`, which differ
//! between systems.

mod air;
mod fewer;
mod file;
mod flicker;
mod lamps;
mod layers;
mod models;
mod pieces;
mod rays;
mod relight;
mod seams;
mod sheets;
mod solve;
mod spread;
mod surface;
mod tree;
mod workers;

pub use air::{Air, Cube, SIDES};
pub use file::{light, light_file};
pub use flicker::{Flicker, flickers};
pub use layers::{Layer, Mixer, Patch, Reach, Rows};
pub use relight::Lit;
pub use surface::Surface;

use glam::{Vec2, Vec3, Vec4};
use map_api::{Face, Map};
use map_visibility::{Areas, Unseen, Visibility};
use render_api::{MAX_LIGHT, Vertex};
use sheets::Sheet;
use solve::{Added, Lights, Solver, Water};
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;
use workers::Workers;

/// Every lightmap is this wide and high, which any graphics card accepts.
pub const PAGE_SIZE: u32 = 512;
const MAX_PAGES: usize = 64;
/// The part of the progress that finding the visible areas takes.
const VIEW_SHARE: f32 = 0.1;
/// The part of the rest that finding the light in the air takes.
const AIR_SHARE: f32 = 0.1;

#[derive(Clone)]
pub struct Level {
    pub parts: Vec<Part>,
    /// RGBA pictures of `PAGE_SIZE` by `PAGE_SIZE`.
    pub pages: Vec<Vec<u8>>,
    pub visibility: Visibility,
    pub air: Air,
    /// Light that is not always there. What `pages` and `air` hold is there without it: the
    /// switched lights are dark, and what blocks light is where the map puts it.
    pub layers: Vec<Layer>,
}

/// Triangles that share a texture and a lightmap, and move together. They are close to each
/// other and mostly seen together. They are not cut where areas meet, so nothing can come
/// apart there.
#[derive(Clone)]
pub struct Part {
    /// Index into `Map::movers`, or `None` for what never moves.
    pub mover: Option<usize>,
    /// Index into `Map::volumes` if it is the surface of water. Its triangles face
    /// up, but it can be seen from below as well.
    pub water: Option<usize>,
    /// Index into `Map::textures`.
    pub texture: usize,
    /// Index into `Level::pages`.
    pub page: usize,
    /// Areas of `Level::visibility` that any of it is in. None for what moves, because it can be in
    /// any of them, and for what nobody can ever see, such as the outer side of a tunnel.
    pub areas: Areas,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Part {
    /// Whether nobody in the map can ever see it. An editor shows it from outside.
    pub fn is_unseen(&self) -> bool {
        self.mover.is_none() && self.areas == Areas::default()
    }
}

impl Level {
    /// Takes out what nobody in the map can ever see, which a game doesn't need.
    pub fn without_unseen(mut self) -> Self {
        self.parts.retain(|part| !part.is_unseen());
        let used = self.parts.iter().map(|part| part.page + 1).max();
        self.pages.truncate(used.unwrap_or(0));
        for layer in &mut self.layers {
            layer.patches.retain(|patch| patch.page < self.pages.len());
        }
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Coarse shadows and a single bounce, in a fraction of a second.
    Preview,
    #[default]
    Full,
    /// Coarser than a preview, to follow someone who is still changing the light.
    Draft,
}

/// How to calculate the light.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub quality: Quality,
    /// Changes nothing about the result.
    pub threads: usize,
}

impl Settings {
    /// Uses the whole computer.
    pub fn new(quality: Quality) -> Self {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        Self { quality, threads }
    }

    /// Leaves one core for a game that goes on meanwhile.
    pub fn in_background(quality: Quality) -> Self {
        let Self { threads, .. } = Self::new(quality);
        Self {
            quality,
            threads: (threads - 1).max(1),
        }
    }
}

/// Fails only if the map needs more lightmaps or more work than the limits.
/// `surfaces` are what the map's textures look like.
pub fn build(map: &Map, surfaces: &[Surface], settings: Settings) -> Result<Level, &'static str> {
    calculate(map, surfaces, settings, |_| true)
}

fn calculate(
    map: &Map,
    surfaces: &[Surface],
    settings: Settings,
    mut on_progress: impl FnMut(f32) -> bool,
) -> Result<Level, &'static str> {
    let start = Instant::now();
    let see_through: Vec<bool> = surfaces.iter().map(Surface::is_see_through).collect();
    let (visibility, unseen) = Visibility::find(map, &see_through);
    let waters = Water::all(map);
    let solver = Solver::new(map, &waters, surfaces, settings.quality, &visibility)?;
    let mut work = 0;
    solver.check(&mut work)?;

    let mut workers = Workers {
        threads: settings.threads,
        on_progress: &mut |share| {
            on_progress(VIEW_SHARE + share / (1.0 + AIR_SHARE) * (1.0 - VIEW_SHARE))
        },
        done: 0.0,
        work,
    };
    let (lights, added) = solver.solve(&mut workers)?;
    let quality = settings.quality;
    let air = Air::new(
        map,
        &solver,
        (&lights, &added),
        quality,
        AIR_SHARE,
        &mut workers,
    )?;

    let is_unseen = find_unseen(&solver, &visibility, &unseen);
    let mut level = assemble(map, &solver, lights, added, &visibility, &is_unseen)?;
    level.air = air;
    tracing::info!(
        shapes = map.brushes.len(),
        models = map.models.len(),
        lights = map.lights.len(),
        lightmaps = level.pages.len(),
        layers = level.layers.len(),
        parts = level.parts.len(),
        spacing = solver.spacing(),
        work = workers.work,
        threads = settings.threads,
        seconds = start.elapsed().as_secs_f32(),
        "calculated the light of the map"
    );
    Ok(level)
}

/// Which sheets nobody can ever see. What moves and water are never among them.
fn find_unseen(solver: &Solver, visibility: &Visibility, unseen: &Unseen) -> Vec<bool> {
    let is_unseen = |sheet: &Sheet| {
        let normal = solver.face(sheet).plane.normal;
        sheet.piece.mover.is_none()
            && solver.water(sheet).is_none()
            && unseen.hides(visibility, &sheet.piece.corners, normal)
    };
    solver.sheets.iter().map(is_unseen).collect()
}

/// Puts the triangles into parts, and their light into lightmaps. `is_unseen` has an entry
/// for each sheet.
fn assemble(
    map: &Map,
    solver: &Solver,
    lights: Vec<Option<Lights>>,
    added: Added,
    visibility: &Visibility,
    is_unseen: &[bool],
) -> Result<Level, &'static str> {
    // What a wall covers of a door can appear when the door moves. It gets the
    // average light of the rest.
    let mut of_movers = vec![(Vec3::ZERO, 0); map.movers.len()];
    let mut added_to: HashMap<usize, BTreeMap<usize, Vec3>> = HashMap::new();
    for (i, (sheet, lights)) in solver.sheets.iter().zip(&lights).enumerate() {
        if let (Some(mover), Some(lights)) = (sheet.piece.mover, lights) {
            let (sum, count) = &mut of_movers[mover];
            *sum += lights.iter().sum::<Vec3>();
            *count += lights.len();
            for (channel, lights) in added.get(i).into_iter().flatten() {
                let sums = added_to.entry(mover).or_default();
                *sums.entry(*channel).or_default() += lights.iter().sum::<Vec3>();
            }
        }
    }
    let covered = |mover: usize| match of_movers[mover] {
        (_, 0) => map.ambient,
        (sum, count) => sum / count as f32,
    };
    let pictures = solver
        .sheets
        .iter()
        .zip(&solver.outlines)
        .zip(lights)
        .zip(added.into_iter().chain(std::iter::repeat_with(Vec::new)))
        .zip(is_unseen)
        .filter_map(|((((sheet, outline), lights), added), &is_unseen)| {
            let even = |light| vec![light; sheet.grid.width * sheet.grid.height];
            let (lights, added) = match (lights, sheet.piece.mover) {
                (Some(lights), _) => (lights, added),
                (None, Some(mover)) => {
                    let count = of_movers[mover].1 as f32;
                    let added = added_to.get(&mover).into_iter().flatten();
                    let added = added.map(|(&channel, &sum)| (channel, even(sum / count)));
                    (even(covered(mover)), added.collect())
                }
                (None, None) => return None, // Nobody can see it.
            };
            let picture = Picture::new(&lights, &added, sheet.grid.width);
            Some((sheet, outline, picture, is_unseen))
        });
    let mut pictures: Vec<(&Sheet, &Vec<Vec3>, Picture, bool)> = pictures.collect();
    // They fill the pages best from the highest to the lowest. Those that change come
    // first, so that they share few pages, and those that nobody sees last, so that a game
    // can do without their pages.
    pictures.sort_by_key(|(_, _, p, is_unseen)| {
        (
            *is_unseen,
            p.added.is_empty(),
            std::cmp::Reverse(p.height()),
        )
    });

    let mut level = Level {
        parts: Vec::new(),
        pages: Vec::new(),
        visibility: visibility.clone(),
        air: Air::default(),
        layers: solver.layers(),
    };
    let mut parts = HashMap::new();
    let mut shelf = Shelf::default();
    let mut patches = 0;
    for (sheet, outline, picture, is_unseen) in pictures {
        let (page, x, y) = shelf.place(picture.width, picture.height());
        if page == level.pages.len() {
            if page == MAX_PAGES {
                return Err("the map has too much surface to light");
            }
            level
                .pages
                .push(vec![255; (PAGE_SIZE * PAGE_SIZE * 4) as usize]);
        }
        let row = picture.width as usize * 4;
        for (i, pixels) in picture.rgba.chunks_exact(row).enumerate() {
            let start = ((y + i as u32) * PAGE_SIZE + x) as usize * 4;
            level.pages[page][start..start + row].copy_from_slice(pixels);
        }
        patches += picture.added.len();
        if patches > file::MAX_PATCHES {
            return Err("the map has too much surface whose light can change");
        }
        for (channel, rgb) in picture.added {
            let width = picture.width;
            level.layers[channel].patches.push(Patch {
                page,
                x,
                y,
                width,
                rgb,
            });
        }
        let mover = sheet.piece.mover;
        let face = solver.face(sheet);
        let texture = face.paint.texture;
        let areas = match mover {
            None if !is_unseen => level.visibility.areas_of(&sheet.piece.corners),
            _ => Areas::default(),
        };
        let water = solver.water(sheet);
        let key = (mover, water, texture, page, areas);
        let part = *parts.entry(key).or_insert_with(|| {
            level.parts.push(Part {
                mover,
                water,
                texture,
                page,
                areas,
                vertices: Vec::new(),
                indices: Vec::new(),
            });
            level.parts.len() - 1
        });
        let corner = Vec2::new(x as f32, y as f32);
        let part = &mut level.parts[part];
        add_piece(part, sheet, outline.clone(), face, corner, picture.is_even);
    }
    level.parts = fewer::join(level.parts, &level.visibility);
    Ok(level)
}

fn add_piece(
    part: &mut Part,
    sheet: &Sheet,
    mut corners: Vec<Vec3>,
    face: &Face,
    corner: Vec2,
    is_even: bool,
) {
    let first = part.vertices.len() as u32;
    let triangles = pieces::triangles(&mut corners);
    let last = Vec2::new(sheet.grid.width as f32, sheet.grid.height as f32) - 1.0;
    for position in corners {
        // `Vec4::dot` adds in another order on some processors.
        let paint = |axis: Vec4| axis.truncate().dot(position) + axis.w;
        let place = match is_even {
            true => Vec2::splat(0.5),
            false => sheet.locate(position).clamp(Vec2::ZERO, last),
        };
        // Points sit at pixel centres, so filtering never reaches a neighbour.
        let light = (corner + place + 0.5) / PAGE_SIZE as f32;
        part.vertices.push(Vertex {
            position: position.into(),
            normal: sheet.facing(position).into(),
            uv: [paint(face.paint.u), paint(face.paint.v)],
            light_uv: light.into(),
        });
    }
    let indices = triangles.into_iter().flatten();
    part.indices.extend(indices.map(|i| first + i));
}

/// The light of a piece as pixels.
struct Picture {
    width: u32,
    rgba: Vec<u8>,
    /// For each channel that adds something, red, green and blue of each pixel.
    added: Vec<(usize, Vec<u8>)>,
    /// Whether all are the same everywhere. Then a few pixels are enough.
    is_even: bool,
}

impl Picture {
    fn new(lights: &[Vec3], added: &[(usize, Lights)], width: usize) -> Self {
        let pixels = |lights: &[Vec3]| lights.iter().map(|&light| pixel(light)).collect();
        let is_even = |pixels: &Vec<[u8; 4]>| pixels.iter().all(|p| *p == pixels[0]);
        let added = added
            .iter()
            .map(|(channel, lights)| (*channel, pixels(lights)));
        let mut added: Vec<(usize, Vec<[u8; 4]>)> = added.collect();
        added.retain(|(_, pixels)| pixels.iter().any(|pixel| pixel[..3] != [0; 3]));
        let pixels: Vec<[u8; 4]> = pixels(lights);
        let is_even = is_even(&pixels) && added.iter().all(|(_, pixels)| is_even(pixels));
        let added = added.into_iter().map(|(channel, pixels)| {
            let count = if is_even { 4 } else { pixels.len() };
            let rgb = pixels.iter().take(count).flat_map(|p| [p[0], p[1], p[2]]);
            (channel, rgb.collect())
        });
        let added = added.collect();
        let (width, pixels) = match is_even {
            true => (2, vec![pixels[0]; 4]),
            false => (width, pixels),
        };
        Self {
            width: width as u32,
            rgba: pixels.into_flattened(),
            added,
            is_even,
        }
    }

    fn height(&self) -> u32 {
        self.rgba.len() as u32 / 4 / self.width
    }
}

/// Lightmaps hold the square root of linear light. That is close to what screens
/// expect, so multiplying it with a picture gives nearly what light does.
fn pixel(light: Vec3) -> [u8; 4] {
    let root = solve::root(light) / MAX_LIGHT;
    // Light that is too strong keeps its color.
    let c = (root / root.max_element().max(1.0) * 255.0).round();
    [c.x as u8, c.y as u8, c.z as u8, 255]
}

/// Fills pages row by row.
#[derive(Default)]
struct Shelf {
    page: usize,
    x: u32,
    y: u32,
    height: u32,
}

impl Shelf {
    fn place(&mut self, width: u32, height: u32) -> (usize, u32, u32) {
        if self.x + width > PAGE_SIZE {
            (self.x, self.y, self.height) = (0, self.y + self.height, 0);
        }
        if self.y + height > PAGE_SIZE {
            *self = Self {
                page: self.page + 1,
                ..Self::default()
            };
        }
        let place = (self.page, self.x, self.y);
        self.x += width;
        self.height = self.height.max(height);
        place
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lightmaps_never_overlap() {
        let mut shelf = Shelf::default();
        let mut used = std::collections::HashSet::new();
        for i in 0..400u32 {
            let (width, height) = (2 + i * 37 % 127, 2 + i * 53 % 127);
            let (page, x0, y0) = shelf.place(width, height);
            for (x, y) in (x0..x0 + width).flat_map(|x| (y0..y0 + height).map(move |y| (x, y))) {
                assert!(x < PAGE_SIZE && y < PAGE_SIZE);
                assert!(used.insert((page, x, y)));
            }
        }
    }
}
