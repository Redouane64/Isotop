// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns a map into what a renderer draws: triangles, and lightmaps that hold
//! how much light reaches every spot, shadows included. It also keeps which
//! parts can be seen from where.
//!
//! Doors and other shapes that move keep the light of the place where the map
//! puts them. They cast no shadows, because those could not move along.

mod file;

pub use file::light;

use glam::{Vec2, Vec3, Vec4};
use map_api::{Brush, Face, Light, Map};
use map_visibility::{Areas, Visibility};
use render_api::Vertex;
use std::collections::HashMap;

/// Every lightmap is this wide and high, which any graphics card accepts.
pub const PAGE_SIZE: u32 = 512;
/// Lighting is calculated this far apart, in metres.
const SPACING: f32 = 0.25;
/// Larger faces get wider spacing instead of more points.
const MAX_POINTS: u32 = 128;
const MAX_PAGES: usize = 64;
/// How often a point or a line may be compared with a brush in one map. That is
/// about half a minute of work, where a hostile map could ask for years.
const MAX_WORK: u64 = 10_000_000_000;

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

/// Fails only if the map needs more lightmaps or more work than the limits.
/// `see_through` says for each of the map's textures whether anything behind it
/// can be seen.
pub fn build(map: &Map, see_through: &[bool]) -> Result<Level, &'static str> {
    calculate(map, see_through, |_| true)
}

fn calculate(
    map: &Map,
    see_through: &[bool],
    mut on_progress: impl FnMut(f32) -> bool,
) -> Result<Level, &'static str> {
    let shapes = Shapes::new(map, see_through);
    let mut level = Level {
        parts: Vec::new(),
        pages: Vec::new(),
        visibility: Visibility::new(map, see_through),
    };
    let mut parts = HashMap::new();
    let mut shelf = Shelf::default();
    let mut work = 0;
    let movers = map.movers.iter().enumerate();
    let movers = movers.flat_map(|(i, m)| m.brushes.iter().map(move |b| (Some(i), b)));
    let faces: Vec<_> = (map.brushes.iter().map(|b| (None, b)))
        .chain(movers)
        .flat_map(|(mover, b)| b.faces().iter().map(move |face| (mover, face)))
        .collect();
    for (done, &(mover, face)) in (1..).zip(&faces) {
        let grid = Grid::new(face);
        let mut around = Around::new(map, &shapes, face);
        if mover.is_some() {
            // What covers a door now may not when it has opened.
            around.covers.clear();
        }
        work += around.work(map, &grid);
        if work > MAX_WORK {
            return Err("the map has too many shapes and lights close together to light");
        }
        let light = grid.light(map, face, &around);
        if !on_progress(done as f32 / faces.len() as f32) {
            return Err("the light is no longer needed");
        }
        let Some(light) = light else {
            continue; // Buried in other brushes, so nobody can see it.
        };
        let (page, x, y) = shelf.place(grid.width, grid.height);
        if page == level.pages.len() {
            if page == MAX_PAGES {
                return Err("the map has too much surface to light");
            }
            level
                .pages
                .push(vec![255; (PAGE_SIZE * PAGE_SIZE * 4) as usize]);
        }
        for (row, colors) in light.chunks_exact(grid.width as usize).enumerate() {
            let start = ((y + row as u32) * PAGE_SIZE + x) as usize * 4;
            for (i, color) in colors.iter().enumerate() {
                let c = (color.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).round();
                let at = start + i * 4;
                level.pages[page][at..at + 3].copy_from_slice(&[c.x as u8, c.y as u8, c.z as u8]);
            }
        }
        let texture = face.paint.texture;
        let areas = match mover {
            None => level.visibility.areas_of(face.corners()),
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
        add_face(&mut level.parts[part], face, &grid, corner);
    }
    Ok(level)
}

fn add_face(part: &mut Part, face: &Face, grid: &Grid, corner: Vec2) {
    let first = part.vertices.len() as u32;
    for &position in face.corners() {
        let p: Vec4 = position.extend(1.0);
        // Points sit at pixel centres, so filtering never reaches a neighbour.
        let light = (corner + grid.locate(position) + 0.5) / PAGE_SIZE as f32;
        part.vertices.push(Vertex {
            position: position.into(),
            uv: [face.paint.u.dot(p), face.paint.v.dot(p)],
            light_uv: light.into(),
        });
    }
    for i in 2..face.corners().len() as u32 {
        part.indices.extend([first, first + i - 1, first + i]);
    }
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

struct Shapes<'a> {
    solid: Vec<&'a Brush>,
    /// Those with at least one see-through face. Light passes through them as if
    /// they were not there.
    see_through: Vec<&'a Brush>,
}

impl<'a> Shapes<'a> {
    fn new(map: &'a Map, see_through: &[bool]) -> Self {
        let is_solid = |brush: &&Brush| map_visibility::hides(brush, see_through);
        let (solid, see_through) = map.brushes.iter().partition(is_solid);
        Self { solid, see_through }
    }
}

/// What can matter to the light on one face.
struct Around<'a> {
    /// Brushes that may cover parts of the face.
    covers: Vec<&'a Brush>,
    /// Lights that may reach it, each with the brushes that may be in between.
    lights: Vec<(&'a Light, Vec<&'a Brush>)>,
}

impl<'a> Around<'a> {
    fn new(map: &'a Map, shapes: &Shapes<'a>, face: &Face) -> Self {
        // Light is calculated slightly above the face.
        let min = face.corners().iter().copied().fold(Vec3::MAX, Vec3::min) - 0.02;
        let max = face.corners().iter().copied().fold(Vec3::MIN, Vec3::max) + 0.02;
        let within = |shapes: &[&'a Brush], min: Vec3, max: Vec3| -> Vec<&'a Brush> {
            let touches = |b: &&Brush| {
                let (low, high) = b.bounds();
                low.cmple(max).all() && high.cmpge(min).all()
            };
            shapes.iter().copied().filter(touches).collect()
        };
        // What is behind glass can be seen, but not the seam between two panes.
        let same = |b: &&Brush| {
            let mut faces = b.faces().iter();
            faces.all(|f| f.paint.texture == face.paint.texture)
        };
        let mut covers = within(&shapes.solid, min, max);
        covers.extend(
            within(&shapes.see_through, min, max)
                .into_iter()
                .filter(same),
        );
        let reaches = |l: &&Light| {
            let height = face.plane.normal.dot(l.position) - face.plane.distance;
            height > 0.0 && l.position.distance(l.position.clamp(min, max)) < l.radius
        };
        let lights = map.lights.iter().filter(reaches);
        Self {
            covers,
            lights: lights
                .map(|l| {
                    let (min, max) = (min.min(l.position), max.max(l.position));
                    (l, within(&shapes.solid, min, max))
                })
                .collect(),
        }
    }

    /// Finding the brushes, comparing every sample with them, and `Grid::fill`.
    fn work(&self, map: &Map, grid: &Grid) -> u64 {
        let find = map.brushes.len() * (1 + self.lights.len()) + map.lights.len();
        let between: usize = self.lights.iter().map(|(_, b)| 1 + b.len()).sum();
        let sample = 4 * (1 + self.covers.len() + between) as u64;
        let (width, height) = (u64::from(grid.width), u64::from(grid.height));
        find as u64 + width * height * (sample + width + height)
    }
}

/// The points on a face where light is calculated.
struct Grid {
    right: Vec3,
    up: Vec3,
    /// The lowest corner, and the distance between points, along both.
    start: Vec2,
    step: Vec2,
    width: u32,
    height: u32,
    /// On the face's plane.
    origin: Vec3,
}

impl Grid {
    fn new(face: &Face) -> Self {
        let normal = face.plane.normal;
        let along = if normal.z.abs() > 0.9 {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let right = along.cross(normal).normalize();
        let up = normal.cross(right);
        let flat = |p: &Vec3| Vec2::new(right.dot(*p), up.dot(*p));
        let start = face.corners().iter().map(flat).fold(Vec2::MAX, Vec2::min);
        let end = face.corners().iter().map(flat).fold(Vec2::MIN, Vec2::max);
        let count = |size: f32| ((size / SPACING).ceil() as u32 + 1).clamp(2, MAX_POINTS);
        let (width, height) = (count(end.x - start.x), count(end.y - start.y));
        Self {
            right,
            up,
            start,
            step: (end - start) / Vec2::new((width - 1) as f32, (height - 1) as f32),
            width,
            height,
            origin: normal * face.plane.distance,
        }
    }

    /// Where a position falls, counted in points.
    fn locate(&self, p: Vec3) -> Vec2 {
        (Vec2::new(self.right.dot(p), self.up.dot(p)) - self.start) / self.step
    }

    fn position(&self, point: Vec2) -> Vec3 {
        let p = self.start + point * self.step;
        self.origin + self.right * p.x + self.up * p.y
    }

    /// The light at every point, row by row. `None` if none of them is in the open.
    fn light(&self, map: &Map, face: &Face, around: &Around) -> Option<Vec<Vec3>> {
        let normal = face.plane.normal;
        let mut points: Vec<Option<Vec3>> = Vec::new();
        for y in 0..self.height {
            for x in 0..self.width {
                // Four samples a point soften the edges of shadows.
                let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                for (dx, dy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
                    let point = Vec2::new(x as f32 + dx, y as f32 + dy);
                    let p = pull_inside(self.position(point), face) + normal * 0.01;
                    if !around.covers.iter().any(|b| b.contains(p)) {
                        sum += map.ambient + light_at(&around.lights, p, normal);
                        count += 1.0;
                    }
                }
                points.push((count > 0.0).then(|| sum / count));
            }
        }
        self.fill(points)
    }

    /// Points buried in another brush take the light of their neighbours,
    /// because it is blended into the visible part next to them.
    fn fill(&self, mut points: Vec<Option<Vec3>>) -> Option<Vec<Vec3>> {
        if points.iter().all(Option::is_none) {
            return None;
        }
        let (width, height) = (self.width as i32, self.height as i32);
        while points.iter().any(Option::is_none) {
            let before = points.clone();
            let near = |x: i32, y: i32| {
                let inside = (0..width).contains(&x) && (0..height).contains(&y);
                inside.then(|| before[(y * width + x) as usize]).flatten()
            };
            for (i, point) in points.iter_mut().enumerate().filter(|(_, p)| p.is_none()) {
                let (x, y) = (i as i32 % width, i as i32 / width);
                let around = [
                    near(x - 1, y),
                    near(x + 1, y),
                    near(x, y - 1),
                    near(x, y + 1),
                ];
                let count = around.iter().flatten().count();
                if count > 0 {
                    *point = Some(around.iter().flatten().sum::<Vec3>() / count as f32);
                }
            }
        }
        points.into_iter().collect()
    }
}

/// Moves a point on the face's plane to just inside the face's edges.
fn pull_inside(mut p: Vec3, face: &Face) -> Vec3 {
    let corners = face.corners();
    for (i, &a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let inward = face.plane.normal.cross(b - a).normalize_or_zero();
        p += inward * (0.01 - inward.dot(p - a)).max(0.0);
    }
    p
}

fn light_at(lights: &[(&Light, Vec<&Brush>)], p: Vec3, normal: Vec3) -> Vec3 {
    let mut total = Vec3::ZERO;
    for (light, between) in lights {
        let to_light = light.position - p;
        let distance = to_light.length().max(0.001);
        let facing = normal.dot(to_light) / distance;
        let near = 1.0 - distance / light.radius;
        if facing > 0.0 && near > 0.0 && !between.iter().any(|b| blocks(b, p, light.position)) {
            total += light.color * facing * near * near;
        }
    }
    total
}

/// Whether the straight line between two points passes through a brush.
fn blocks(brush: &Brush, from: Vec3, to: Vec3) -> bool {
    let (min, max) = brush.bounds();
    if from.max(to).cmplt(min).any() || from.min(to).cmpgt(max).any() {
        return false;
    }
    let (mut enter, mut leave) = (0.0f32, 1.0f32);
    for face in brush.faces() {
        let a = face.plane.normal.dot(from) - face.plane.distance;
        let b = face.plane.normal.dot(to) - face.plane.distance;
        if a >= 0.0 && b >= 0.0 {
            return false;
        }
        if a > 0.0 {
            enter = enter.max(a / (a - b));
        } else if b > 0.0 {
            leave = leave.min(a / (a - b));
        }
    }
    enter < leave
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
