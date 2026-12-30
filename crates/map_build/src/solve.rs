// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Calculates how much light reaches every spot of a map.
//!
//! 1. Rays from each point to every lamp find the direct light and the shadows.
//! 2. Rays in all directions from fewer points collect what other surfaces
//!    reflect, and the light of the sky. Each round is one more bounce.
//!
//! Light is kept as linear light, where that of two lamps can be added up.

use crate::air::SIDES;
use crate::lamps::{self, FAR, Lamp};
use crate::pieces::{self, Frame, Piece};
use crate::rays::Rays;
use crate::seams::{self, Seam};
use crate::sheets::{BOUNCE_SPACING, Grid, LIFT, OfFace, Sheet};
use crate::surface::Surface;
use crate::workers::{MAX_WORK, TOO_CROWDED, Workers};
use crate::{Quality, spread};
use assets::Transparency;
use glam::{Vec2, Vec3};
use map_api::{Brush, Face, Map, Volume};
use map_visibility::{Areas, Visibility};
use std::f32::consts::SQRT_2;
use std::ops::Range;

/// If the light were calculated less often, it would show nothing useful.
const MAX_SPACING: f32 = 2.0;
/// Points in all lightmaps together.
const MAX_POINTS: f32 = 3_000_000.0;
/// The same after faces are cut. Many thin pieces across a face have more points
/// than the face, because each has a whole rectangle of them.
const MAX_CUT_POINTS: usize = 4 * MAX_POINTS as usize;
/// Points in a lightmap, along each side. The piece is a little smaller.
const MAX_SIDE: f32 = 120.0;
/// Places around a point whose light is averaged. They reach over half of the
/// way to the next points, or the edges of shadows would look like stairs.
const SPOTS: usize = 16;
const SPOT_REACH: f32 = 0.8;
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
                work: 1e8,
            },
            Quality::Full => Self {
                spacing: 0.125,
                shadow: [8, lamps::MAX_POINTS],
                bounces: &[32, 32, 256],
                work: 1.5e9,
            },
        }
    }
}

/// The shapes of a map as light sees them.
pub struct Scene<'a> {
    map: &'a Map,
    surfaces: &'a [Surface],
    /// Those that never move, then those of movers, and then the waters.
    brushes: Vec<&'a Brush>,
    waters: &'a [Water],
    /// Those that stop light, and their positions in `brushes`.
    solid: Rays,
    solid_brushes: Vec<(usize, &'a Brush)>,
    /// The others that never move.
    panes: Rays,
    pane_brushes: Vec<(usize, &'a Brush)>,
    /// What each of them lets through, and what it adds.
    pane_colors: Vec<(Vec3, Vec3)>,
}

/// The space of water. Light passes through it as through a pane, and only its
/// upper side is a surface.
pub struct Water {
    /// Index into `Map::volumes`.
    volume: usize,
    shape: Brush,
}

impl Water {
    pub fn all(map: &Map) -> Vec<Self> {
        let volumes = map.volumes.iter().enumerate();
        volumes
            .filter_map(|(volume, v)| {
                let shape = v.water()?;
                Some(Self { volume, shape })
            })
            .collect()
    }
}

impl<'a> Scene<'a> {
    pub fn new(map: &'a Map, waters: &'a [Water], surfaces: &'a [Surface]) -> Self {
        let mut brushes: Vec<&Brush> = map.brushes.iter().collect();
        let see_through: Vec<bool> = surfaces.iter().map(Surface::is_see_through).collect();
        let (solid_brushes, mut panes): (Vec<_>, Vec<_>) = (brushes.iter().copied().enumerate())
            .partition(|(_, brush)| map_visibility::hides(brush, &see_through));
        let movers = map.movers.iter().flat_map(|mover| &mover.brushes);
        brushes.extend(movers);
        let first_water = brushes.len();
        brushes.extend(waters.iter().map(|water| &water.shape));
        panes.extend(brushes.iter().copied().enumerate().skip(first_water));
        let mut scene = Self {
            map,
            surfaces,
            brushes,
            waters,
            solid: Rays::new(solid_brushes.iter().map(|(_, b)| *b)),
            solid_brushes,
            panes: Rays::new(panes.iter().map(|(_, b)| *b)),
            pane_brushes: panes,
            pane_colors: Vec::new(),
        };
        let panes = scene.pane_brushes.iter().map(|&(index, brush)| {
            if scene.water(index).is_some() {
                // See-through as far as its picture is, whatever its material says.
                let look = Surface {
                    transparency: Transparency::Blended,
                    ..scene.surface(brush.faces()[0].paint.texture)
                };
                return (look.lets_through(), look.shine());
            }
            let faces = brush.faces().iter();
            let mut looks = faces.map(|face| scene.surface(face.paint.texture));
            let look = looks.find(Surface::is_see_through).unwrap_or_default();
            (look.lets_through(), look.shine())
        });
        scene.pane_colors = panes.collect();
        scene
    }

    /// Which volume of the map a shape is, if it is water.
    pub fn water(&self, brush: usize) -> Option<usize> {
        let first = self.brushes.len() - self.waters.len();
        Some(self.waters[brush.checked_sub(first)?].volume)
    }

    /// Every face that can be seen, with its shape and its position there.
    fn faces(&self) -> impl Iterator<Item = (usize, usize, &'a Face)> {
        let brushes = self.brushes.iter().enumerate();
        let faces = brushes.flat_map(|(i, &b)| b.faces().iter().enumerate().map(move |f| (i, f)));
        let faces = faces.map(|(i, (j, face))| (i, j, face));
        faces.filter(|(i, _, face)| self.water(*i).is_none() || face.plane.normal.z > 0.5)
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
        let waters = self.waters.iter().map(|_| None);
        let movers: Vec<Option<usize>> = still.chain(movers).chain(waters).collect();
        for (brush, i, face) in self.faces() {
            let mover = movers[brush];
            let parts = match mover {
                // What covers a door now may not when it has opened.
                Some(_) => vec![face.corners().to_vec()],
                None => {
                    let (solid, rays) = (&self.solid_brushes, &self.solid);
                    let (corners, normal) = (face.corners(), face.plane.normal);
                    let open = pieces::open_parts(corners, normal, brush, solid, rays, &mut cuts);
                    match self.water(brush) {
                        Some(volume) => self.open_water(volume, open, &mut cuts),
                        None => open,
                    }
                }
            };
            pieces.extend(parts.into_iter().map(|corners| Piece {
                mover,
                brush,
                face: i,
                corners,
            }));
        }
        pieces
    }

    /// The parts of the surface of water that no other water continues above. Of
    /// two at the same height, the first one has the surface.
    fn open_water(
        &self,
        volume: usize,
        mut parts: Vec<Vec<Vec3>>,
        cuts: &mut pieces::Cuts,
    ) -> Vec<Vec<Vec3>> {
        let top = self.map.volumes[volume].max.z;
        for water in self.waters {
            let Volume { min, max, .. } = self.map.volumes[water.volume];
            let is_first = max.z == top && water.volume < volume;
            if min.z <= top && (max.z > top || is_first) {
                let sides = [
                    (Vec3::X, max.x),
                    (Vec3::NEG_X, -min.x),
                    (Vec3::Y, max.y),
                    (Vec3::NEG_Y, -min.y),
                ];
                parts = pieces::outside(parts, &sides, Vec3::Z, cuts);
            }
        }
        parts
    }

    /// Whether a spot on a see-through shape is in another one of the same kind,
    /// so that both look like one.
    fn is_seam(&self, piece: &Piece, spot: Vec3, work: &mut u64) -> bool {
        let texture = self.face(piece).paint.texture;
        if self.water(piece.brush).is_some() || !self.surface(texture).is_see_through() {
            return false;
        }
        let near = self.panes.near(spot, spot);
        *work += near.len() as u64;
        near.into_iter().any(|pane| {
            let (index, brush) = self.pane_brushes[pane];
            let mut faces = brush.faces().iter();
            self.water(index).is_none()
                && brush.contains(spot)
                && faces.all(|f| f.paint.texture == texture)
        })
    }
}

/// The light on a piece, point by point.
pub type Lights = Vec<Vec3>;

pub struct Solver<'a> {
    scene: Scene<'a>,
    visibility: &'a Visibility,
    lamps: Vec<Lamp>,
    /// The areas that light can get to. `None` for all of them.
    lit: Option<Areas>,
    /// Faces that are lamps, by shape and face, in order.
    shining: Vec<(usize, usize)>,
    effort: Effort,
    /// By shape and face.
    of_face: Vec<Vec<OfFace>>,
    pub sheets: Vec<Sheet>,
}

impl<'a> Solver<'a> {
    /// Fails if the map is too much work, which takes at most about a second.
    pub fn new(
        map: &'a Map,
        waters: &'a [Water],
        surfaces: &'a [Surface],
        quality: Quality,
        visibility: &'a Visibility,
    ) -> Result<Self, &'static str> {
        let mut scene = Scene::new(map, waters, surfaces);
        let (mut lamps, shining) = lamps::all(map, &scene.solid, &|texture| scene.surface(texture));
        for ((brush, _), (_, shine)) in scene.pane_brushes.iter().zip(&mut scene.pane_colors) {
            // A small one is a lamp already.
            if shining.iter().any(|(lamp, _)| lamp == brush) {
                *shine = Vec3::ZERO;
            }
        }
        lamps.iter_mut().for_each(|lamp| lamp.look(visibility));
        let mut solver = Self {
            lit: lit(&scene, &lamps, visibility),
            scene,
            visibility,
            lamps,
            shining,
            effort: Effort::new(quality),
            of_face: Vec::new(),
            sheets: Vec::new(),
        };
        solver.effort.spacing = solver.affordable_spacing()?;
        solver.cut()?;
        Ok(solver)
    }

    pub fn face(&self, sheet: &Sheet) -> &'a Face {
        self.scene.face(&sheet.piece)
    }

    /// Which volume of the map a sheet is the surface of, if it is water.
    pub fn water(&self, sheet: &Sheet) -> Option<usize> {
        self.scene.water(sheet.piece.brush)
    }

    /// Whether any light can get to a sheet, on whatever way. Outside of a closed
    /// map, none can.
    fn is_lit(&self, sheet: &Sheet) -> bool {
        self.lit.is_none_or(|lit| lit.overlaps(&sheet.areas))
    }

    pub fn spacing(&self) -> f32 {
        self.effort.spacing
    }

    /// Tries a few places of the map to find out how much work it is, and puts
    /// the points as close together as that allows.
    fn affordable_spacing(&self) -> Result<f32, &'static str> {
        let faces = || self.scene.faces();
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
            let sheet = self.sample(brush, index, face, i);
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

    /// A small piece somewhere on a face.
    fn sample(&self, brush: usize, index: usize, face: &Face, number: usize) -> Sheet {
        let corners = face.corners();
        let frame = Frame::new(face.plane.normal);
        // Somewhere between its middle and one of its corners.
        let middle = corners.iter().sum::<Vec3>() / corners.len() as f32;
        let part = (number * 5 % 8) as f32 / 8.0;
        let place = middle.lerp(corners[number % corners.len()], part);
        let (right, up) = (frame.right * 0.2, frame.up * 0.2);
        let piece = Piece {
            mover: None,
            brush,
            face: index,
            corners: [-right - up, right - up, right + up, up - right]
                .map(|way| place + way)
                .into(),
        };
        Sheet::new(piece, face, BOUNCE_SPACING, self.visibility)
    }

    /// Cuts the faces into pieces, and puts the points further apart if those have
    /// too many.
    fn cut(&mut self) -> Result<(), &'static str> {
        let parts = self.scene.parts();
        loop {
            self.sheets = self.sheets_of(&parts);
            let points = self.sheets.iter().map(|sheet| sheet.grid.count());
            if points.sum::<usize>() <= MAX_CUT_POINTS {
                break;
            }
            self.effort.spacing *= SQRT_2;
            if self.effort.spacing > FAR {
                return Err(TOO_CROWDED);
            }
        }
        let faces = |brush: &&Brush| vec![0..0; brush.faces().len()];
        let mut of_face: Vec<Vec<Range<usize>>> = self.scene.brushes.iter().map(faces).collect();
        for (i, sheet) in self.sheets.iter().enumerate() {
            let range = &mut of_face[sheet.piece.brush][sheet.piece.face];
            *range = if range.end == 0 { i } else { range.start }..i + 1;
        }
        let find = |ranges: Vec<Range<usize>>| {
            let ranges = ranges.into_iter();
            ranges
                .map(|range| OfFace::new(&self.sheets, range))
                .collect()
        };
        self.of_face = of_face.into_iter().map(find).collect();
        Ok(())
    }

    fn sheets_of(&self, parts: &[Piece]) -> Vec<Sheet> {
        let spacing = self.effort.spacing;
        let mut pieces = Vec::new();
        for part in parts {
            let frame = Frame::new(self.scene.face(part).plane.normal);
            let tiles = pieces::tiles(part.corners.clone(), &frame, spacing * MAX_SIDE);
            pieces.extend(tiles.into_iter().map(|corners| Piece { corners, ..*part }));
        }
        pieces::join(&mut pieces);
        pieces.retain(|piece| piece.corners.len() >= 3);
        let sheet = |piece: Piece| {
            let face = self.scene.face(&piece);
            Sheet::new(piece, face, spacing, self.visibility)
        };
        pieces.into_iter().map(sheet).collect()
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
        let seams = self.seams(workers)?;
        seams::close(&seams, &self.sheets, &mut bounced, |sheet, place| {
            (&sheet.coarse, sheet.coarse_position(place))
        });
        let ambient = self.scene.map.ambient;
        let lights = self.sheets.iter().zip(direct).zip(bounced);
        let lights = lights.map(|((sheet, direct), bounced)| {
            let mut lights = direct?;
            for (i, light) in lights.iter_mut().enumerate() {
                let bounced = bounced.as_ref().map(|b| sheet.blend(b, i));
                *light += ambient + bounced.unwrap_or_default();
            }
            // As in lightmaps, where it is blended.
            Some(lights.into_iter().map(root).collect())
        });
        let mut lights: Vec<Option<Lights>> = lights.collect();
        seams::close(&seams, &self.sheets, &mut lights, |sheet, place| {
            (&sheet.grid, sheet.locate(place))
        });
        for light in lights.iter_mut().flatten().flatten() {
            *light *= *light;
        }
        Ok(lights)
    }

    /// Everywhere that two sheets look like one surface.
    fn seams(&self, workers: &mut Workers) -> Result<Vec<Seam>, &'static str> {
        let edges = seams::Edges::new(&self.sheets, self.effort.spacing);
        let found = workers.run(0.0, self.sheets.len(), |i, work| edges.seams(i, work))?;
        Ok(found.into_iter().flatten().collect())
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
        let room = sheet.grid.spacing.max_element() + LIFT;
        *work += self.lamps.len() as u64 / 8;
        let normal = sheet.frame.normal;
        let lamps = self.lamps.iter();
        // Each with the shape that was in the way last.
        let mut lamps: Vec<(&Lamp, Option<usize>)> = lamps
            .filter(|lamp| lamp.may_reach(min - room, max + room, normal, sheet.distance))
            .filter(|lamp| lamp.is_seen(&sheet.areas))
            .map(|lamp| (lamp, None))
            .collect();
        // Without light, only whether a point is covered matters.
        let spots = if self.is_lit(sheet) { SPOTS } else { 1 };
        let points = columns.map(|x| {
            let around = spread::in_square().take(spots);
            let around = around.map(|p| sheet.position(place(x) + (p * 2.0 - 1.0) * SPOT_REACH));
            let spots = around.filter_map(|p| sheet.spot(&self.scene.solid, p, work));
            let mut spots: Vec<Vec3> = spots.collect();
            spots.retain(|&spot| !self.scene.is_seam(&sheet.piece, spot, work));
            (!spots.is_empty()).then(|| {
                let normal = sheet.facing(sheet.position(place(x)));
                let lamps = lamps.iter_mut();
                lamps
                    .map(|(lamp, last)| self.direct(lamp, last, &spots, normal, work))
                    .sum()
            })
        });
        points.collect()
    }

    fn direct(
        &self,
        lamp: &Lamp,
        last: &mut Option<usize>,
        spots: &[Vec3],
        normal: Vec3,
        work: &mut u64,
    ) -> Vec3 {
        let [first, all] = self.effort.shadow;
        let first = if lamp.is_close(spots[0]) { all } else { first };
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
            if self.scene.solid.is_blocked_again(spot, from, last, work) {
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
        let spot = sheet.spot(&scene.solid, place, work)?;
        if !self.is_lit(sheet) {
            return Some(Vec3::ZERO);
        }
        let Frame { right, up, normal } = Frame::new(sheet.facing(place));
        let plane = sheet.frame.normal;
        let sum: Vec3 = (rays.iter())
            .map(|ray| {
                let along = right * ray.x + up * ray.y + normal * ray.z;
                // On a curve, some would go into the flat face. They bounce off it.
                let along = along - plane * (2.0 * plane.dot(along).min(0.0));
                self.arriving(spot, along, read, work)
            })
            .sum();
        Some(sum / rays.len() as f32)
    }

    /// The light that comes to a spot from one direction, without that of lamps.
    fn arriving(
        &self,
        spot: Vec3,
        along: Vec3,
        read: &dyn Fn(usize, usize, Vec3) -> Vec3,
        work: &mut u64,
    ) -> Vec3 {
        let scene = &self.scene;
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
    }

    /// What every sheet sends out, for `around`. `lights` is what `solve` returned.
    pub fn sent_at_last(&self, lights: &[Option<Lights>]) -> Vec<Lights> {
        let ambient = self.scene.map.ambient;
        let sheets = self.sheets.iter().zip(lights);
        let sent = sheets.map(|(sheet, lights)| {
            let lights = lights.as_ref();
            // As between the bounces, the ambient light is not reflected.
            let lights = lights.map(|l| l.iter().map(|&light| light - ambient).collect());
            self.sent(sheet, &lights, &None)
        });
        sent.collect()
    }

    pub fn solid(&self) -> &Rays {
        &self.scene.solid
    }

    /// The light that arrives in the air, on surfaces that look along each of
    /// `SIDES`. `rays` go evenly in all directions, and `shadow` ones to each lamp.
    pub fn around(
        &self,
        spot: Vec3,
        rays: &[Vec3],
        shadow: usize,
        sent: &[Lights],
        work: &mut u64,
    ) -> [Vec3; 6] {
        let ambient = self.scene.map.ambient;
        let areas = self
            .visibility
            .area(spot)
            .map(|area| Areas::from_iter([area]));
        let is_dark = areas.is_some_and(|areas| self.lit.is_some_and(|lit| !lit.overlaps(&areas)));
        if is_dark {
            return [ambient; 6];
        }
        let mut cube = [Vec3::ZERO; 6];
        let mut counts = [0.0; 6];
        let read = |brush, face, place| self.read(sent, brush, face, place);
        for &ray in rays {
            let light = self.arriving(spot, ray, &read, work);
            for ((sum, count), side) in cube.iter_mut().zip(&mut counts).zip(SIDES) {
                let share = side.dot(ray).max(0.0);
                *sum += light * share;
                *count += share;
            }
        }
        for (sum, count) in cube.iter_mut().zip(counts) {
            *sum = ambient + *sum / count.max(1.0);
        }
        *work += self.lamps.len() as u64 / 8;
        let lamps = self.lamps.iter().filter(|lamp| lamp.reaches(spot));
        for lamp in lamps.filter(|lamp| areas.is_none_or(|areas| lamp.is_seen(&areas))) {
            let count = shadow.min(lamp.count());
            let mut last = None;
            for point in 0..count {
                let sides = SIDES.map(|side| lamp.at(spot, side, point));
                let Some((_, from)) = sides.iter().flatten().next().copied() else {
                    continue;
                };
                *work += 1;
                if self
                    .scene
                    .solid
                    .is_blocked_again(spot, from, &mut last, work)
                {
                    continue;
                }
                let color = self.scene.through(spot, from, work).0 / count as f32;
                for (sum, side) in cube.iter_mut().zip(sides) {
                    *sum += side.map_or(Vec3::ZERO, |(light, _)| light * color);
                }
            }
        }
        cube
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
        let mut best = (f32::MAX, 0);
        for &i in self.of_face[brush][face].near(place) {
            let distance = match sent[i].is_empty() {
                true => continue,
                false => self.sheets[i].outside(place),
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

/// The areas that light can get to, however often it bounces.
fn lit(scene: &Scene, lamps: &[Lamp], visibility: &Visibility) -> Option<Areas> {
    let map = scene.map;
    if map.sky != Vec3::ZERO || map.sun.is_some() {
        return None;
    }
    let mut lit = Areas::default();
    for lamp in lamps {
        lit = lit.or(&lamp.seen?);
    }
    let waters = scene.waters.iter().map(|water| &water.shape);
    let faces = map.brushes.iter().chain(waters).flat_map(Brush::faces);
    for face in faces.filter(|face| scene.surface(face.paint.texture).shine() != Vec3::ZERO) {
        lit = lit.or(&visibility.areas_of(face.corners()));
    }
    loop {
        let reached = (0..visibility.areas()).filter(|&area| lit.has(area));
        let next = reached.fold(lit, |all, area| all.or(visibility.visible(area)));
        if next == lit {
            return Some(lit);
        }
        lit = next;
    }
}

/// The square root of each color, or 0 if it is negative.
pub fn root(light: Vec3) -> Vec3 {
    let light = light.max(Vec3::ZERO);
    Vec3::new(light.x.sqrt(), light.y.sqrt(), light.z.sqrt())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    /// Low walls cut a huge floor into slivers, and each has a rectangle of
    /// points around it.
    #[test]
    fn slivers_need_no_more_points_than_allowed() {
        let mut text = String::from(
            "isotope-map 1\nspawn at 0 0 0\nbox min -900 -900 -1 max 900 900 0 texture a\n",
        );
        for i in 0..250 {
            let x = i as f32 * 3.0 - 375.0;
            let shape = format!("box min {x} -800 0 max {} 800 0.1", x + 0.05);
            writeln!(text, "{shape} texture a turn 45").unwrap();
        }
        let map = map_text::parse(text.as_bytes()).unwrap();
        let visibility = Visibility::new(&map, &[]);
        let solver = Solver::new(&map, &[], &[], Quality::Preview, &visibility).unwrap();
        let points = solver.sheets.iter().map(|sheet| sheet.grid.count());
        let points: usize = points.sum();
        assert!(points <= MAX_CUT_POINTS, "{points}");
        assert!(solver.sheets.len() > 250);
    }
}
