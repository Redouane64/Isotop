// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Calculates how much light reaches every spot of a map.
//!
//! 1. Rays from each point to every lamp find the direct light and the shadows.
//! 2. Rays in all directions from fewer points collect what other surfaces
//!    reflect, and the light of the sky. Each round is one more bounce.
//!
//! Light is kept as linear light, where that of two lamps can be added up.

use crate::lamps::{self, FAR, Lamp};
use crate::pieces::{self, Frame, Piece};
use crate::rays::Rays;
use crate::surface::Surface;
use crate::workers::{MAX_WORK, TOO_CROWDED, Workers};
use crate::{Quality, spread};
use glam::{Vec2, Vec3};
use map_api::{Brush, Face, Map};
use std::f32::consts::SQRT_2;
use std::ops::Range;

/// How far above a surface its light is calculated, in metres.
const LIFT: f32 = 0.01;
/// Points for bounced light are at least this far apart, because it changes
/// slowly.
const BOUNCE_SPACING: f32 = 0.5;
/// If the light were calculated less often, it would show nothing useful.
const MAX_SPACING: f32 = 2.0;
/// Points in all lightmaps together.
const MAX_POINTS: f32 = 3_000_000.0;
/// Points in a lightmap, along each side. The piece is a little smaller.
const MAX_SIDE: f32 = 120.0;
/// Places around a point whose light is averaged.
const SPOTS: usize = 8;
/// Places in the map that show how much work it is.
const SAMPLES: usize = 96;
/// The samples stop when they took this much work: about a second.
const MAX_SAMPLE_WORK: u64 = 100_000_000;

struct Effort {
    /// Metres between points, if that is not too much work.
    spacing: f32,
    /// Rays to a lamp: the first ones, and all if those don't agree.
    shadow: [usize; 2],
    /// Rays in all directions, for each bounce.
    bounces: &'static [usize],
    /// If the map is more work than this, the points are further apart.
    work: f32,
}

impl Effort {
    fn new(quality: Quality) -> Self {
        match quality {
            Quality::Preview => Self {
                spacing: 0.5,
                shadow: [2, 8],
                bounces: &[48],
                work: 2e8,
            },
            Quality::Full => Self {
                spacing: 0.125,
                shadow: [SPOTS, lamps::MAX_POINTS],
                bounces: &[32, 32, 256],
                work: 2e9,
            },
        }
    }
}

/// The shapes of a map as light sees them.
pub struct Scene<'a> {
    map: &'a Map,
    surfaces: &'a [Surface],
    /// Those that never move, and then those of movers.
    brushes: Vec<&'a Brush>,
    /// Those that stop light, and their positions in `brushes`.
    solid: Rays,
    solid_brushes: Vec<(usize, &'a Brush)>,
    /// The others that never move.
    panes: Rays,
    pane_brushes: Vec<(usize, &'a Brush)>,
    /// What each of them lets through, and what it adds.
    pane_colors: Vec<(Vec3, Vec3)>,
}

impl<'a> Scene<'a> {
    pub fn new(map: &'a Map, surfaces: &'a [Surface]) -> Self {
        let brushes: Vec<&Brush> = map.brushes.iter().collect();
        let see_through: Vec<bool> = surfaces.iter().map(Surface::is_see_through).collect();
        let (solid_brushes, panes): (Vec<_>, Vec<_>) = (brushes.iter().copied().enumerate())
            .partition(|(_, brush)| map_visibility::hides(brush, &see_through));
        let mut scene = Self {
            map,
            surfaces,
            brushes,
            solid: Rays::new(solid_brushes.iter().map(|(_, b)| *b)),
            solid_brushes,
            panes: Rays::new(panes.iter().map(|(_, b)| *b)),
            pane_brushes: panes,
            pane_colors: Vec::new(),
        };
        let panes = scene.pane_brushes.iter().map(|(_, brush)| {
            let faces = brush.faces().iter();
            let mut looks = faces.map(|face| scene.surface(face.paint.texture));
            let look = looks.find(Surface::is_see_through).unwrap_or_default();
            (look.lets_through(), look.shine())
        });
        scene.pane_colors = panes.collect();
        let movers = map.movers.iter().flat_map(|mover| &mover.brushes);
        scene.brushes.extend(movers);
        scene
    }

    fn surface(&self, texture: usize) -> Surface {
        self.surfaces.get(texture).copied().unwrap_or_default()
    }

    pub fn face(&self, piece: &Piece) -> &'a Face {
        &self.brushes[piece.brush].faces()[piece.face]
    }

    /// The colors of the panes between two points, and what they add.
    fn through(&self, from: Vec3, to: Vec3, work: &mut u64) -> (Vec3, Vec3) {
        let (mut left, mut added) = (Vec3::ONE, Vec3::ZERO);
        if !self.panes.is_empty() {
            self.panes.all(from, to, work, |pane| {
                let (color, shine) = self.pane_colors[pane];
                left *= color;
                added += shine;
            });
        }
        (left, added)
    }

    /// Every face, cut where walls stand on it.
    fn parts(&self) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut cuts = pieces::Cuts::default();
        let still = self.map.brushes.iter().map(|_| None);
        let movers = self.map.movers.iter().enumerate();
        let movers = movers.flat_map(|(i, mover)| mover.brushes.iter().map(move |_| Some(i)));
        for (brush, mover) in still.chain(movers).enumerate() {
            for (i, face) in self.brushes[brush].faces().iter().enumerate() {
                let parts = match mover {
                    // What covers a door now may not when it has opened.
                    Some(_) => vec![face.corners().to_vec()],
                    None => {
                        let (solid, rays) = (&self.solid_brushes, &self.solid);
                        pieces::open_parts(face, brush, solid, rays, &mut cuts)
                    }
                };
                pieces.extend(parts.into_iter().map(|corners| Piece {
                    mover,
                    brush,
                    face: i,
                    corners,
                }));
            }
        }
        pieces
    }

    /// Whether a spot on a see-through shape is in another one of the same kind,
    /// so that both look like one.
    fn is_seam(&self, piece: &Piece, spot: Vec3) -> bool {
        let texture = self.face(piece).paint.texture;
        self.surface(texture).is_see_through()
            && self.panes.near(spot, spot).into_iter().any(|pane| {
                let (_, brush) = self.pane_brushes[pane];
                let mut faces = brush.faces().iter();
                brush.contains(spot) && faces.all(|f| f.paint.texture == texture)
            })
    }
}

/// Points in rows on a face, counted from the origin of the world, so that faces
/// in the same plane share them.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub spacing: f32,
    first: [i32; 2],
    pub width: usize,
    pub height: usize,
}

impl Grid {
    /// All points that matter to a shape, when what is between them is blended.
    fn new(corners: &[Vec3], frame: &Frame, spacing: f32) -> Self {
        let flat = |p: &Vec3| Vec2::new(frame.right.dot(*p), frame.up.dot(*p)) / spacing;
        let min = corners.iter().map(flat).fold(Vec2::MAX, Vec2::min);
        let max = corners.iter().map(flat).fold(Vec2::MIN, Vec2::max);
        Self::around(min, max, spacing)
    }

    /// `min` and `max` are counted in points.
    fn around(min: Vec2, max: Vec2, spacing: f32) -> Self {
        let min = min.floor();
        let size = (max.ceil() - min).max(Vec2::ONE);
        Self {
            spacing,
            first: [min.x as i32, min.y as i32],
            width: size.x as usize + 1,
            height: size.y as usize + 1,
        }
    }

    /// The same points, for a grid where each stands for `step` by `step` of these.
    fn coarser(&self, step: usize) -> Self {
        let from_origin = |n: i32| (n as f32 - (step as f32 - 1.0) / 2.0) / step as f32;
        let [left, bottom] = self.first;
        let (right, top) = (
            left + self.width as i32 - 1,
            bottom + self.height as i32 - 1,
        );
        let min = Vec2::new(from_origin(left), from_origin(bottom));
        let max = Vec2::new(from_origin(right), from_origin(top));
        Self::around(min, max, self.spacing * step as f32)
    }

    fn count(&self) -> usize {
        self.width * self.height
    }
}

/// A piece with its points.
pub struct Sheet {
    pub piece: Piece,
    pub frame: Frame,
    /// Of its plane.
    distance: f32,
    pub grid: Grid,
    /// The points for bounced light. Each stands for `step` by `step` others.
    coarse: Grid,
    step: usize,
}

impl Sheet {
    fn new(piece: Piece, face: &Face, spacing: f32) -> Self {
        let frame = Frame::new(face.plane.normal);
        let step = ((BOUNCE_SPACING / spacing) - 0.01).ceil().max(1.0) as usize;
        let grid = Grid::new(&piece.corners, &frame, spacing);
        Self {
            coarse: grid.coarser(step),
            grid,
            step,
            distance: face.plane.distance,
            piece,
            frame,
        }
    }

    /// Where a position on the face falls, counted in points of `grid`.
    pub fn locate(&self, p: Vec3) -> Vec2 {
        let place = Vec2::new(self.frame.right.dot(p), self.frame.up.dot(p));
        place / self.grid.spacing - Vec2::from(self.grid.first.map(|n| n as f32))
    }

    /// A place on the face, counted in points of `grid` from the origin.
    fn position(&self, at: Vec2) -> Vec3 {
        let at = at * self.grid.spacing;
        let Frame { right, up, normal } = self.frame;
        normal * self.distance + right * at.x + up * at.y
    }

    /// Of a point of the coarse grid, in the same units.
    fn coarse_place(&self, x: usize, y: usize) -> Vec2 {
        let [left, bottom] = self.coarse.first;
        let index = Vec2::new((left + x as i32) as f32, (bottom + y as i32) as f32);
        index * self.step as f32 + (self.step as f32 - 1.0) / 2.0
    }

    /// Where a position on the face falls, counted in points of `coarse`.
    fn coarse_position(&self, p: Vec3) -> Vec2 {
        self.in_coarse(self.locate(p))
    }

    /// The same for a place that is counted in points of `grid`.
    fn in_coarse(&self, at: Vec2) -> Vec2 {
        let step = self.step as f32;
        let from_origin = at + Vec2::from(self.grid.first.map(|n| n as f32));
        let coarse = (from_origin - (step - 1.0) / 2.0) / step;
        coarse - Vec2::from(self.coarse.first.map(|n| n as f32))
    }

    /// The light of the coarse grid at a point of the fine one.
    fn blend(&self, lights: &Lights, point: usize) -> Vec3 {
        let (x, y) = (point % self.grid.width, point / self.grid.width);
        let at = self.in_coarse(Vec2::new(x as f32, y as f32));
        let Grid { width, height, .. } = self.coarse;
        let at = at.clamp(
            Vec2::ZERO,
            Vec2::new((width - 1) as f32, (height - 1) as f32),
        );
        let (left, bottom) = (at.x as usize, at.y as usize);
        let (right, top) = ((left + 1).min(width - 1), (bottom + 1).min(height - 1));
        let part = at - at.floor();
        let row = |y: usize| {
            let start = y * width;
            lights[start + left].lerp(lights[start + right], part.x)
        };
        row(bottom).lerp(row(top), part.y)
    }

    /// Moves a place on the plane to just inside the edges of the piece.
    fn pull_inside(&self, place: Vec3) -> Vec3 {
        let corners = &self.piece.corners;
        let edges = || {
            let next = corners.iter().cycle().skip(1);
            corners.iter().zip(next).map(|(&a, &b)| {
                let inward = self.frame.normal.cross(b - a).normalize_or_zero();
                (a, inward)
            })
        };
        let mut p = place;
        for (a, inward) in edges() {
            p += inward * (LIFT - inward.dot(p - a)).max(0.0);
        }
        // Between edges that are very close together there is no such place.
        if edges().any(|(a, inward)| inward.dot(p - a) < 0.0) {
            p = corners.iter().sum::<Vec3>() / corners.len() as f32;
        }
        p
    }

    /// Where to calculate the light that counts for a place on the plane. That is
    /// just above it, if the surface goes on there without anything in between,
    /// or else at the nearest edge of the piece. `None` if a shape covers it.
    fn spot(&self, scene: &Scene, place: Vec3, work: &mut u64) -> Option<Vec3> {
        let lift = self.frame.normal * LIFT;
        let near = self.pull_inside(place);
        if near != place
            && self.piece.mover.is_none()
            && scene.solid.has(place - lift, work)
            && !scene.solid.is_blocked(near + lift, place + lift, work)
        {
            return Some(place + lift);
        }
        let spot = near + lift;
        (!scene.solid.has(spot, work)).then_some(spot)
    }
}

/// The light on a piece, point by point.
pub type Lights = Vec<Vec3>;

pub struct Solver<'a> {
    scene: Scene<'a>,
    lamps: Vec<Lamp>,
    /// Faces that are lamps, by shape and face, in order.
    shining: Vec<(usize, usize)>,
    effort: Effort,
    /// The sheets of each face, by shape and face.
    of_face: Vec<Vec<Range<usize>>>,
    pub sheets: Vec<Sheet>,
}

impl<'a> Solver<'a> {
    /// Fails if the map is too much work, which takes at most about a second.
    pub fn new(
        map: &'a Map,
        surfaces: &'a [Surface],
        quality: Quality,
    ) -> Result<Self, &'static str> {
        let mut scene = Scene::new(map, surfaces);
        let (lamps, shining) = lamps::all(map, &scene.solid, &|texture| scene.surface(texture));
        for ((brush, _), (_, shine)) in scene.pane_brushes.iter().zip(&mut scene.pane_colors) {
            // A small one is a lamp already.
            if shining.iter().any(|(lamp, _)| lamp == brush) {
                *shine = Vec3::ZERO;
            }
        }
        let mut solver = Self {
            scene,
            lamps,
            shining,
            effort: Effort::new(quality),
            of_face: Vec::new(),
            sheets: Vec::new(),
        };
        solver.effort.spacing = solver.affordable_spacing()?;
        solver.cut();
        Ok(solver)
    }

    pub fn face(&self, sheet: &Sheet) -> &'a Face {
        self.scene.face(&sheet.piece)
    }

    pub fn spacing(&self) -> f32 {
        self.effort.spacing
    }

    /// Tries a few places of the map to find out how much work it is, and puts
    /// the points as close together as that allows.
    fn affordable_spacing(&self) -> Result<f32, &'static str> {
        let faces = || {
            let brushes = self.scene.brushes.iter().enumerate();
            brushes.flat_map(|(i, b)| b.faces().iter().enumerate().map(move |(j, f)| (i, j, f)))
        };
        let area = |face: &Face| pieces::area(face.corners(), face.plane.normal);
        let total: f32 = faces().map(|(_, _, face)| area(face)).sum();
        let mut samples = Vec::new();
        let mut before = 0.0;
        for (brush, index, face) in faces() {
            before += area(face);
            // Where the samples are due, evenly by area.
            while samples.len() < SAMPLES
                && before >= total * (samples.len() as f32 + 0.5) / SAMPLES as f32
            {
                samples.push((brush, index, face));
            }
        }
        let rays = spread::upwards(32);
        let (mut direct, mut bounced, mut count) = (0, 0, 0u64);
        for (i, (brush, index, face)) in samples.into_iter().enumerate() {
            let piece = Piece {
                mover: None,
                brush,
                face: index,
                corners: face.corners().to_vec(),
            };
            let sheet = Sheet::new(piece, face, BOUNCE_SPACING);
            let at = i * 7919 % sheet.grid.count();
            let (x, y) = (at % sheet.grid.width, at / sheet.grid.width);
            self.direct_row(&sheet, y, x..x + 1, &mut direct);
            let place = sheet.position(sheet.coarse_place(x, y));
            self.collect(&sheet, place, &rays, &|_, _, _| Vec3::ZERO, &mut bounced);
            count += 1;
            if direct + bounced > MAX_SAMPLE_WORK {
                break;
            }
        }
        let count = count.max(1) as f32;
        let point = direct as f32 / count;
        let ray = bounced as f32 / count / rays.len() as f32;
        let ray = ray * self.effort.bounces.iter().sum::<usize>() as f32;
        let mut spacing = self.effort.spacing;
        loop {
            // A face of 1 by 1 metres with a spacing of 1 has 2 by 2 points.
            let points = |spacing: f32| -> f32 {
                let of_face = |face: &Face| (area(face).sqrt() / spacing + 1.5).powi(2);
                faces().map(|(_, _, face)| of_face(face)).sum()
            };
            let (fine, coarse) = (points(spacing), points(spacing.max(BOUNCE_SPACING)));
            let work = fine * point + coarse * ray;
            let is_last = spacing * SQRT_2 > MAX_SPACING * 1.01;
            if fine > MAX_POINTS || work > self.effort.work && !is_last {
                spacing *= SQRT_2;
                continue;
            }
            // The rest is for what the samples missed.
            let is_too_much = work > MAX_WORK as f32 * 0.7;
            return if is_too_much {
                Err(TOO_CROWDED)
            } else {
                Ok(spacing)
            };
        }
    }

    fn cut(&mut self) {
        let spacing = self.effort.spacing;
        let mut pieces = Vec::new();
        for Piece {
            mover,
            brush,
            face,
            corners,
        } in self.scene.parts()
        {
            let normal = self.scene.brushes[brush].faces()[face].plane.normal;
            let tiles = pieces::tiles(corners, &Frame::new(normal), spacing * MAX_SIDE);
            pieces.extend(tiles.into_iter().map(|corners| Piece {
                mover,
                brush,
                face,
                corners,
            }));
        }
        pieces::join(&mut pieces);
        pieces.retain(|piece| piece.corners.len() >= 3);
        let faces = self
            .scene
            .brushes
            .iter()
            .map(|b| vec![0..0; b.faces().len()]);
        self.of_face = faces.collect();
        for (i, piece) in pieces.iter().enumerate() {
            let range = &mut self.of_face[piece.brush][piece.face];
            *range = if range.end == 0 { i } else { range.start }..i + 1;
        }
        let sheet = |piece: Piece| {
            let face = self.scene.face(&piece);
            Sheet::new(piece, face, spacing)
        };
        self.sheets = pieces.into_iter().map(sheet).collect();
    }

    /// The light on every sheet, or `None` where it is covered.
    pub fn solve(&self, workers: &mut Workers) -> Result<Vec<Option<Lights>>, &'static str> {
        let rows = |grid: fn(&Sheet) -> &Grid| -> Vec<(usize, usize)> {
            let sheets = self.sheets.iter().enumerate();
            sheets
                .flat_map(|(i, s)| (0..grid(s).height).map(move |y| (i, y)))
                .collect()
        };
        let fine = rows(|sheet| &sheet.grid);
        let direct = workers.run(0.5, fine.len(), |i, work| {
            let (sheet, y) = (&self.sheets[fine[i].0], fine[i].1);
            self.direct_row(sheet, y, 0..sheet.grid.width, work)
        })?;
        let direct = self.whole(&fine, direct, |sheet| &sheet.grid);

        let coarse = rows(|sheet| &sheet.coarse);
        let mut bounced: Vec<Option<Lights>> = self.sheets.iter().map(|_| None).collect();
        let bounces = self.effort.bounces;
        for &count in bounces {
            let sent: Vec<Lights> = (self.sheets.iter().zip(&direct).zip(&bounced))
                .map(|((sheet, direct), bounced)| self.sent(sheet, direct, bounced))
                .collect();
            let rays = spread::upwards(count);
            let share = 0.5 * count as f32 / bounces.iter().sum::<usize>() as f32;
            let found = workers.run(share, coarse.len(), |i, work| {
                let (sheet, y) = (&self.sheets[coarse[i].0], coarse[i].1);
                let read = |brush, face, place| self.read(&sent, brush, face, place);
                let row = (0..sheet.coarse.width).map(|x| {
                    let place = sheet.position(sheet.coarse_place(x, y));
                    self.collect(sheet, place, &rays, &read, work)
                });
                row.collect()
            })?;
            bounced = self.whole(&coarse, found, |sheet| &sheet.coarse);
        }
        let ambient = self.scene.map.ambient;
        let lights = self.sheets.iter().zip(direct).zip(bounced);
        let lights = lights.map(|((sheet, direct), bounced)| {
            let mut lights = direct?;
            for (i, light) in lights.iter_mut().enumerate() {
                let bounced = bounced.as_ref().map(|b| sheet.blend(b, i));
                *light += ambient + bounced.unwrap_or_default();
            }
            Some(lights)
        });
        Ok(lights.collect())
    }

    /// Puts rows together, and fills in the points that are covered.
    fn whole(
        &self,
        rows: &[(usize, usize)],
        lights: Vec<Vec<Option<Vec3>>>,
        grid: fn(&Sheet) -> &Grid,
    ) -> Vec<Option<Lights>> {
        let mut all: Vec<Vec<Option<Vec3>>> = self.sheets.iter().map(|_| Vec::new()).collect();
        for ((sheet, _), row) in rows.iter().zip(lights) {
            all[*sheet].extend(row);
        }
        let sheets = all.into_iter().zip(&self.sheets);
        sheets
            .map(|(points, sheet)| fill(points, grid(sheet).width))
            .collect()
    }

    /// The direct light on some points in a row.
    fn direct_row(
        &self,
        sheet: &Sheet,
        y: usize,
        columns: Range<usize>,
        work: &mut u64,
    ) -> Vec<Option<Vec3>> {
        let [left, bottom] = sheet.grid.first;
        let place = |x: usize| Vec2::new((left + x as i32) as f32, (bottom + y as i32) as f32);
        let ends = [columns.start, columns.end - 1].map(|x| sheet.position(place(x)));
        let (min, max) = pieces::bounds(&ends);
        let room = sheet.grid.spacing + LIFT;
        *work += self.lamps.len() as u64 / 8;
        let normal = sheet.frame.normal;
        let lamps = self.lamps.iter();
        let lamps: Vec<&Lamp> = lamps
            .filter(|lamp| lamp.may_reach(min - room, max + room, normal, sheet.distance))
            .collect();
        let points = columns.map(|x| {
            let around = spread::in_square().take(SPOTS);
            let around = around.map(|p| sheet.position(place(x) + p - 0.5));
            let spots = around.filter_map(|p| sheet.spot(&self.scene, p, work));
            let mut spots: Vec<Vec3> = spots.collect();
            spots.retain(|&spot| !self.scene.is_seam(&sheet.piece, spot));
            (!spots.is_empty()).then(|| {
                let lamps = lamps.iter();
                lamps
                    .map(|lamp| self.direct(lamp, &spots, normal, work))
                    .sum()
            })
        });
        points.collect()
    }

    fn direct(&self, lamp: &Lamp, spots: &[Vec3], normal: Vec3, work: &mut u64) -> Vec3 {
        let [first, all] = self.effort.shadow;
        let (mut open, mut closed) = (0, 0);
        let (mut sum, mut count) = (Vec3::ZERO, 0);
        for i in 0..all {
            if i == first && (open == 0 || closed == 0) {
                break;
            }
            count += 1;
            let spot = spots[i % spots.len()];
            *work += 1;
            let Some((light, from)) = lamp.at(spot, normal, i % lamp.count()) else {
                continue;
            };
            if self.scene.solid.is_blocked(spot, from, work) {
                closed += 1;
            } else {
                open += 1;
                sum += light * self.scene.through(spot, from, work).0;
            }
        }
        sum / count as f32
    }

    /// The light that arrives from everywhere but the lamps. `read` tells what
    /// a face sends out at a place.
    fn collect(
        &self,
        sheet: &Sheet,
        place: Vec3,
        rays: &[Vec3],
        read: &dyn Fn(usize, usize, Vec3) -> Vec3,
        work: &mut u64,
    ) -> Option<Vec3> {
        let scene = &self.scene;
        let spot = sheet.spot(scene, place, work)?;
        let Frame { right, up, normal } = sheet.frame;
        let sum: Vec3 = (rays.iter())
            .map(|ray| {
                let along = right * ray.x + up * ray.y + normal * ray.z;
                let hit = scene.solid.first(spot, along, FAR, work);
                let distance = hit.as_ref().map_or(FAR, |hit| hit.distance);
                let place = spot + along * distance;
                let (color, shine) = scene.through(spot, place, work);
                let light = match hit {
                    None if along.z > 0.0 => scene.map.sky,
                    None => Vec3::ZERO,
                    Some(hit) => {
                        let (brush, shape) = scene.solid_brushes[hit.brush];
                        let facing = shape.faces().iter().enumerate();
                        let facing = facing.filter(|(_, f)| f.plane.normal.dot(along) < 0.0);
                        let height = |f: &Face| f.plane.normal.dot(place) - f.plane.distance;
                        // The face that it went through is the nearest.
                        let face = facing.max_by(|a, b| height(a.1).total_cmp(&height(b.1)));
                        face.map_or(Vec3::ZERO, |(face, _)| read(brush, face, place))
                    }
                };
                light * color + shine
            })
            .sum();
        Some(sum / rays.len() as f32)
    }

    /// What a sheet sends out at every point of its coarse grid.
    fn sent(&self, sheet: &Sheet, direct: &Option<Lights>, bounced: &Option<Lights>) -> Lights {
        let Some(direct) = direct else {
            return Vec::new();
        };
        let surface = self
            .scene
            .surface(self.scene.face(&sheet.piece).paint.texture);
        let face = (sheet.piece.brush, sheet.piece.face);
        let shine = match self.shining.binary_search(&face) {
            Ok(_) => Vec3::ZERO, // A lamp already.
            Err(_) => surface.shine(),
        };
        let (grid, coarse) = (&sheet.grid, &sheet.coarse);
        let points = (0..coarse.count()).map(|i| {
            let (x, y) = (i % coarse.width, i / coarse.width);
            // The points that it stands for, or else the nearest.
            let range = |axis: usize, at: usize, size: usize| {
                let start = (coarse.first[axis] + at as i32) * sheet.step as i32 - grid.first[axis];
                let last = size as i32 - 1;
                start.clamp(0, last)..=(start + sheet.step as i32 - 1).clamp(0, last)
            };
            let (columns, rows) = (range(0, x, grid.width), range(1, y, grid.height));
            let count = columns.clone().count() * rows.clone().count();
            let rows = rows.flat_map(|y| columns.clone().map(move |x| (x, y)));
            let sum: Vec3 = rows
                .map(|(x, y)| direct[y as usize * grid.width + x as usize])
                .sum();
            let light = sum / count as f32 + bounced.as_ref().map_or(Vec3::ZERO, |b| b[i]);
            surface.color * light + shine
        });
        points.collect()
    }

    fn read(&self, sent: &[Lights], brush: usize, face: usize, place: Vec3) -> Vec3 {
        let normal = self.scene.brushes[brush].faces()[face].plane.normal;
        // How far a place is outside of a piece.
        let outside = |sheet: &Sheet| {
            let corners = &sheet.piece.corners;
            let next = corners.iter().cycle().skip(1);
            let edges = corners.iter().zip(next);
            let outside =
                edges.map(|(&a, &b)| normal.cross(b - a).normalize_or_zero().dot(a - place));
            outside.fold(f32::MIN, f32::max)
        };
        let sheets = self.of_face[brush][face].clone();
        let mut best = (f32::MAX, 0);
        for i in sheets {
            let distance = match sent[i].is_empty() {
                true => continue,
                false => outside(&self.sheets[i]),
            };
            if distance < best.0 {
                best = (distance, i);
            }
            if distance <= 0.0 {
                break;
            }
        }
        if best.0 == f32::MAX {
            return Vec3::ZERO;
        }
        let sheet = &self.sheets[best.1];
        let at = (sheet.coarse_position(place) + 0.5).max(Vec2::ZERO);
        let x = (at.x as usize).min(sheet.coarse.width - 1);
        let y = (at.y as usize).min(sheet.coarse.height - 1);
        sent[best.1][y * sheet.coarse.width + x]
    }
}

/// Points without light take that of the nearest ones that have it. `None` if
/// there are none. Those that are covered matter because their light is blended
/// into the visible part next to them.
fn fill(mut points: Vec<Option<Vec3>>, width: usize) -> Option<Lights> {
    let near = |i: usize| {
        let sides = [
            (!i.is_multiple_of(width)).then(|| i - 1),
            (i % width + 1 < width).then_some(i + 1),
            i.checked_sub(width),
            Some(i + width),
        ];
        sides.into_iter().flatten()
    };
    let mut next: Vec<usize> = (0..points.len()).filter(|i| points[*i].is_none()).collect();
    if next.len() == points.len() {
        return None;
    }
    while !next.is_empty() {
        let mut found = Vec::new();
        for &i in &next {
            let lights = near(i).filter_map(|j| points.get(j).copied().flatten());
            let (sum, count) = lights.fold((Vec3::ZERO, 0), |(sum, n), light| (sum + light, n + 1));
            if count > 0 {
                found.push((i, sum / count as f32));
            }
        }
        for &(i, light) in &found {
            points[i] = Some(light);
        }
        let around = found.iter().flat_map(|(i, _)| near(*i));
        next = around
            .filter(|&i| points.get(i).is_some_and(Option::is_none))
            .collect();
        next.sort_unstable();
        next.dedup();
    }
    points.into_iter().collect()
}
