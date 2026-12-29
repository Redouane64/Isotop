// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns a map into what a renderer draws: triangles, and lightmaps that hold
//! how much light reaches every spot, shadows and bounced light included. It also
//! keeps which parts can be seen from where.
//!
//! Doors and other shapes that move keep the light of the place where the map
//! puts them. They cast no shadows, because those could not move along.
//!
//! The same map gives the same result on every computer, with any number of
//! threads. So nothing here may use functions such as `f32::sin`, which differ
//! between systems.

mod file;
mod lamps;
mod pieces;
mod rays;
mod solve;
mod spread;
mod surface;
mod workers;

pub use file::light;
pub use surface::Surface;

use glam::{Vec2, Vec3};
use map_api::{Face, Map};
use map_visibility::{Areas, Visibility};
use render_api::{MAX_LIGHT, Vertex};
use solve::{Lights, Sheet, Solver};
use std::collections::HashMap;
use std::time::Instant;
use workers::Workers;

/// Every lightmap is this wide and high, which any graphics card accepts.
pub const PAGE_SIZE: u32 = 512;
const MAX_PAGES: usize = 64;
/// The part of the progress that finding the visible areas takes.
const VIEW_SHARE: f32 = 0.1;

pub struct Level {
    pub parts: Vec<Part>,
    /// RGBA pictures of `PAGE_SIZE` by `PAGE_SIZE`.
    pub pages: Vec<Vec<u8>>,
    pub visibility: Visibility,
}

/// Triangles that share a texture, a lightmap, and all areas that they are in, and
/// move together. They are not cut where areas meet, so nothing can come apart
/// there.
pub struct Part {
    /// Index into `Map::movers`, or `None` for what never moves.
    pub mover: Option<usize>,
    /// Index into `Map::textures`.
    pub texture: usize,
    /// Index into `Level::pages`.
    pub page: usize,
    /// Areas of `Level::visibility`. None for what moves, because it can be in
    /// any of them.
    pub areas: Areas,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Coarse shadows and a single bounce, in a fraction of a second.
    Preview,
    #[default]
    Full,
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
    // First, because this refuses what would take too long.
    let solver = Solver::new(map, surfaces, settings.quality)?;
    let see_through: Vec<bool> = surfaces.iter().map(Surface::is_see_through).collect();
    let visibility = Visibility::new(map, &see_through);
    let mut workers = Workers {
        threads: settings.threads,
        on_progress: &mut |share| on_progress(VIEW_SHARE + share * (1.0 - VIEW_SHARE)),
        done: 0.0,
        work: 0,
    };
    let lights = solver.solve(&mut workers)?;
    let level = assemble(map, &solver, lights, visibility)?;
    tracing::info!(
        shapes = map.brushes.len(),
        lights = map.lights.len(),
        lightmaps = level.pages.len(),
        spacing = solver.spacing(),
        work = workers.work,
        threads = settings.threads,
        seconds = start.elapsed().as_secs_f32(),
        "calculated the light of the map"
    );
    Ok(level)
}

/// Puts the triangles into parts, and their light into lightmaps.
fn assemble(
    map: &Map,
    solver: &Solver,
    lights: Vec<Option<Lights>>,
    visibility: Visibility,
) -> Result<Level, &'static str> {
    // What a wall covers of a door can appear when the door moves. It gets the
    // average light of the rest.
    let mut of_movers = vec![(Vec3::ZERO, 0); map.movers.len()];
    for (sheet, lights) in solver.sheets.iter().zip(&lights) {
        if let (Some(mover), Some(lights)) = (sheet.piece.mover, lights) {
            let (sum, count) = &mut of_movers[mover];
            *sum += lights.iter().sum::<Vec3>();
            *count += lights.len();
        }
    }
    let covered = |mover: usize| match of_movers[mover] {
        (_, 0) => map.ambient,
        (sum, count) => sum / count as f32,
    };
    let pictures = solver
        .sheets
        .iter()
        .zip(lights)
        .filter_map(|(sheet, lights)| {
            let lights = match (lights, sheet.piece.mover) {
                (Some(lights), _) => lights,
                (None, Some(mover)) => vec![covered(mover); sheet.grid.width * sheet.grid.height],
                (None, None) => return None, // Nobody can see it.
            };
            Some((sheet, Picture::new(&lights, sheet.grid.width)))
        });
    let mut pictures: Vec<(&Sheet, Picture)> = pictures.collect();
    // They fill the pages best from the highest to the lowest.
    pictures.sort_by_key(|(_, picture)| std::cmp::Reverse(picture.height()));

    let mut level = Level {
        parts: Vec::new(),
        pages: Vec::new(),
        visibility,
    };
    let mut parts = HashMap::new();
    let mut shelf = Shelf::default();
    for (sheet, picture) in pictures {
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
        let mover = sheet.piece.mover;
        let face = solver.face(sheet);
        let texture = face.paint.texture;
        let areas = match mover {
            None => level.visibility.areas_of(&sheet.piece.corners),
            Some(_) => Areas::default(),
        };
        let key = (mover, texture, page, areas);
        let part = *parts.entry(key).or_insert_with(|| {
            level.parts.push(Part {
                mover,
                texture,
                page,
                areas,
                vertices: Vec::new(),
                indices: Vec::new(),
            });
            level.parts.len() - 1
        });
        let corner = Vec2::new(x as f32, y as f32);
        add_piece(&mut level.parts[part], sheet, face, corner, picture.is_even);
    }
    Ok(level)
}

fn add_piece(part: &mut Part, sheet: &Sheet, face: &Face, corner: Vec2, is_even: bool) {
    let first = part.vertices.len() as u32;
    let mut corners = sheet.piece.corners.clone();
    let triangles = pieces::triangles(&mut corners);
    let last = Vec2::new(sheet.grid.width as f32, sheet.grid.height as f32) - 1.0;
    for position in corners {
        let p = position.extend(1.0);
        let place = match is_even {
            true => Vec2::splat(0.5),
            false => sheet.locate(position).clamp(Vec2::ZERO, last),
        };
        // Points sit at pixel centres, so filtering never reaches a neighbour.
        let light = (corner + place + 0.5) / PAGE_SIZE as f32;
        part.vertices.push(Vertex {
            position: position.into(),
            uv: [face.paint.u.dot(p), face.paint.v.dot(p)],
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
    /// Whether it is the same everywhere. Then a few pixels are enough.
    is_even: bool,
}

impl Picture {
    fn new(lights: &[Vec3], width: usize) -> Self {
        let pixels: Vec<[u8; 4]> = lights.iter().map(|&light| pixel(light)).collect();
        let is_even = pixels.iter().all(|p| *p == pixels[0]);
        let (width, pixels) = match is_even {
            true => (2, vec![pixels[0]; 4]),
            false => (width, pixels),
        };
        Self {
            width: width as u32,
            rgba: pixels.into_flattened(),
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
    let light = light.max(Vec3::ZERO);
    let root = Vec3::new(light.x.sqrt(), light.y.sqrt(), light.z.sqrt()) / MAX_LIGHT;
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

    const ROOM: &str = "isotope-map 1
        ambient 10 10 10
        spawn at 0 0 0
        light at 0 0 3 brightness 1 radius 10
        box min -4 -4 -1 max 4 4 0 texture floor
        box min -0.5 -0.5 1 max 0.5 0.5 1.2 texture shelf";

    /// The brightness of the floor under a position.
    fn floor(level: &Level, x: f32, y: f32) -> u8 {
        let part = &level.parts[0];
        let mut faces = part.vertices.as_chunks::<4>().0.iter();
        let corners = faces
            .find(|f| f.iter().all(|v| v.position[2] == 0.0))
            .unwrap();
        let min = corners
            .iter()
            .find(|v| v.position[..2] == [-4., -4.])
            .unwrap();
        let max = corners
            .iter()
            .find(|v| v.position[..2] == [4., 4.])
            .unwrap();
        let at = |i: usize, p: f32| {
            let t = (p + 4.0) / 8.0;
            let uv = min.light_uv[i] + (max.light_uv[i] - min.light_uv[i]) * t;
            (uv * PAGE_SIZE as f32) as usize
        };
        level.pages[part.page][(at(1, y) * PAGE_SIZE as usize + at(0, x)) * 4]
    }

    #[test]
    fn light_fades_with_distance_and_casts_shadows() {
        let level = build(&map_text::parse(ROOM.as_bytes()).unwrap(), &[]).unwrap();
        assert_eq!(floor(&level, 0.0, 0.0), 10, "the shelf shades the middle");
        assert!(floor(&level, 1.5, 0.0) > 80);
        assert!(floor(&level, 1.5, 0.0) > floor(&level, 3.5, 0.0));
        assert!(floor(&level, 3.5, 0.0) > 10);
        assert_eq!(floor(&level, 1.5, 0.0), floor(&level, 0.0, -1.5));
    }

    #[test]
    fn maps_that_would_take_forever_are_refused() {
        let mut map = map_text::parse(ROOM.as_bytes()).unwrap();
        map.brushes = vec![map.brushes[0].clone(); map_api::MAX_BRUSHES];
        map.lights = vec![map.lights[0]; map_api::MAX_LIGHTS];
        assert!(build(&map, &[]).is_err());
    }

    #[test]
    fn buried_faces_are_left_out() {
        let map = format!("{ROOM}\nbox min -3 -3 -0.8 max -2 -2 -0.2 texture hidden");
        let map = map_text::parse(map.as_bytes()).unwrap();
        let hidden = map.textures.iter().position(|t| t == "hidden").unwrap();
        let level = build(&map, &[]).unwrap();
        assert!(level.parts.iter().all(|p| p.texture != hidden));
    }

    #[test]
    fn a_door_keeps_its_hidden_faces_and_casts_no_shadow() {
        let map = map_text::parse(
            format!("{ROOM} entity door\nentity door name door").as_bytes(), // The shelf.
        )
        .unwrap();
        let level = build(&map, &[]).unwrap();
        assert!(floor(&level, 0.0, 0.0) > 80, "the shelf's shadow is gone");

        let sunk = "box min -3 -3 -0.8 max -2 -2 0 texture hidden entity door";
        let map = format!("{ROOM}\nentity door name door\n{sunk}\n{sunk}");
        let map = map_text::parse(map.as_bytes()).unwrap();
        let level = build(&map, &[]).unwrap();
        let hidden: Vec<_> = level.parts.iter().filter(|p| p.mover == Some(0)).collect();
        let triangles: usize = hidden.iter().map(|p| p.indices.len() / 3).sum();
        assert_eq!(triangles, 2 * 6 * 2);
        assert!(level.parts.iter().any(|p| p.mover.is_none()));
    }

    #[test]
    fn light_and_views_pass_through_glass() {
        let map = map_text::parse(ROOM.as_bytes()).unwrap();
        let level = build(&map, &[false, true]).unwrap();
        assert!(floor(&level, 0.0, 0.0) > 80, "a glass shelf has no shadow");

        // Two panes that touch each other, between two walls.
        let map = "isotope-map 1
            ambient 10 10 10
            spawn at 0 0 0
            box min 0 0 0 max 1 1 1 texture wall
            box min 1 0 0 max 2 1 1 texture glass
            box min 2 0 0 max 3 1 1 texture glass
            box min 3 0 0 max 4 1 1 texture wall";
        let map = map_text::parse(map.as_bytes()).unwrap();
        let faces = |see_through| {
            let level = build(&map, see_through).unwrap();
            let count = |texture| {
                let parts = level.parts.iter().filter(|p| p.texture == texture);
                parts.map(|p| p.indices.len() / 6).sum::<usize>()
            };
            [count(0), count(1)]
        };
        assert_eq!(faces(&[]), [5 + 5, 4 + 4]);
        assert_eq!(faces(&[false, true]), [6 + 6, 4 + 4]);
    }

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
