// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Calculates how much light reaches every spot of a map.
//!
//! 1. Rays from each point to every lamp find the direct light and the shadows.
//! 2. Rays in all directions from fewer points collect what other surfaces
//!    reflect, and the light of the sky. Each round is one more bounce.
//!
//! Light is kept as linear light, where that of two lamps can be added up.

mod changing;

use crate::air::SIDES;
use crate::lamps::{self, FAR, Lamp};
use crate::layers::Layer;
use crate::models::{self, Models};
use crate::pieces::{self, Frame, Piece};
use crate::rays::{Part, Rays};
use crate::seams::{self, Seam};
use crate::sheets::{Coarse, Grid, LIFT, OfFace, Sheet};
use crate::surface::Surface;
use crate::workers::{MAX_SOLVE_WORK, TOO_CROWDED, Workers};
use crate::{Quality, spread};
use assets::Transparency;
use glam::{Vec2, Vec3};
use map_api::{Brush, Face, Light, Map, Volume};
use map_visibility::{Areas, Visibility};
use std::collections::HashMap;
use std::f32::consts::SQRT_2;
use std::ops::Range;

use changing::Door;
pub use changing::{Added, Channels, MAX_LAYERS, Sent};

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
/// Points in a block, along each side.
const BLOCK: i32 = 4;
/// Rays from a block start up to this far beyond it, as a share of its size, so that
/// the edge of a shadow is not missed.
const BEYOND: f32 = 0.25;
/// The share of the light on a block below which a lamp is as bright everywhere,
/// also if something hides a part of it.
const FAINT: f32 = 0.03;
/// Places in the map that show how much work it is.
const SAMPLES: usize = 96;
/// Their points, in metres.
const SAMPLE_SPACING: f32 = 0.25;
/// The samples stop when they took this much work: about a second.
const MAX_SAMPLE_WORK: u64 = 100_000_000;
/// Points that are tried for each kind of light when the sheets are known: at first, and
/// at most if they were less work than this.
const TRIES: usize = 128;
const MAX_TRIES: usize = 8 * TRIES;
const ENOUGH_WORK: u64 = 10_000_000;

struct Effort {
    /// Metres between points for the light of the sun, of other lamps, and for
    /// bounced light, which changes slowly. It is more if that is too much work.
    spacing: [f32; 3],
    /// How much is too much for each.
    work: [f32; 3],
    /// Rays to a lamp: the first ones, and all if those don't agree.
    shadow: [usize; 2],
    /// Rays from a block of points to a lamp.
    block: usize,
    /// Rays in all directions, for each bounce.
    bounces: &'static [usize],
}

impl Effort {
    fn new(quality: Quality) -> Self {
        match quality {
            Quality::Draft => Self {
                spacing: [1.0; 3],
                work: [5e6, 1e7, 1e7],
                shadow: [2, 4],
                block: 4,
                bounces: &[24],
            },
            Quality::Preview => Self {
                spacing: [0.5; 3],
                work: [2e7, 1e8, 1e8],
                shadow: [2, 8],
                block: 4,
                bounces: &[48],
            },
            Quality::Full => Self {
                spacing: [0.125, 0.125, 0.5],
                work: [2.5e8, 1.6e9, 1e9],
                shadow: [8, lamps::MAX_POINTS],
                block: 16,
                bounces: &[32, 32, 256],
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
    /// What stops only light straight from a lamp, the sun or the sky.
    models: Models,
    /// Those of movers that stop light where the map puts them: each with its position in
    /// `brushes`, and that of its mover in `doors`.
    blockers: Rays,
    blocker_brushes: Vec<(usize, &'a Brush, usize)>,
    pub doors: Vec<Door>,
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
        // Light does not notice those that nobody sees.
        let seen = (brushes.iter().copied().enumerate()).filter(|(_, brush)| !brush.unseen);
        let (solid_brushes, mut panes): (Vec<_>, Vec<_>) =
            seen.partition(|(_, brush)| map_visibility::hides(brush, &see_through));
        let movers = map.movers.iter().flat_map(|mover| &mover.brushes);
        brushes.extend(movers);
        let (doors, blocker_brushes) = changing::doors(map, &see_through);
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
            models: Models::new(map),
            blockers: Rays::new(blocker_brushes.iter().map(|(_, b, _)| *b)),
            blocker_brushes,
            doors,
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

    /// What a line from a point meets first, and how far away. No shape if it starts in a
    /// door, where it is dark.
    fn first(&self, from: Vec3, along: Vec3, work: &mut u64) -> Option<(f32, Option<usize>)> {
        let hit = self.solid.first(from, along, FAR, work);
        let end = hit.as_ref().map_or(FAR, |hit| hit.distance);
        if !self.blockers.is_empty()
            && let Some(hit) = self.blockers.first(from, along, end, work)
        {
            let brush = (hit.distance > 0.0).then(|| self.blocker_brushes[hit.brush].0);
            return Some((hit.distance, brush));
        }
        hit.map(|hit| (hit.distance, Some(self.solid_brushes[hit.brush].0)))
    }

    /// The face that a line went through which has come to this place on a shape.
    fn face_hit(&self, brush: usize, along: Vec3, place: Vec3) -> Option<usize> {
        let facing = self.brushes[brush].faces().iter().enumerate();
        let facing = facing.filter(|(_, f)| f.plane.normal.dot(along) < 0.0);
        let height = |f: &Face| f.plane.normal.dot(place) - f.plane.distance;
        // It is the nearest.
        let face = facing.max_by(|a, b| height(a.1).total_cmp(&height(b.1)));
        face.map(|(face, _)| face)
    }

    /// Every face that can be seen, with its shape and its position there.
    fn faces(&self) -> impl Iterator<Item = (usize, usize, &'a Face)> {
        let brushes = self.brushes.iter().enumerate();
        let faces = brushes.flat_map(|(i, &b)| b.faces().iter().enumerate().map(move |f| (i, f)));
        let faces = faces.map(|(i, (j, face))| (i, j, face));
        let faces = faces.filter(|(i, ..)| !self.brushes[*i].unseen);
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
                Some(_) => vec![(face.corners().to_vec(), None)],
                None => {
                    let (solid, rays) = (&self.solid_brushes, &self.solid);
                    let (corners, normal) = (face.corners(), face.plane.normal);
                    let open = pieces::open_parts(corners, normal, brush, solid, rays, &mut cuts);
                    let open = match self.water(brush) {
                        Some(volume) => self.open_water(volume, open, &mut cuts),
                        None => open,
                    };
                    self.under_doors(open, normal, &mut cuts)
                }
            };
            pieces.extend(parts.into_iter().map(|(corners, under)| Piece {
                mover,
                brush,
                face: i,
                corners,
                under,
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

/// Lamps whose light is calculated together.
#[derive(Clone, Copy)]
struct Source<'a> {
    lamps: &'a [Lamp],
    /// Counts only what passes this door, a position in `Scene::doors`, and no other. `None`
    /// for what passes none.
    through: Option<usize>,
}

impl<'a> From<&'a [Lamp]> for Source<'a> {
    fn from(lamps: &'a [Lamp]) -> Self {
        Self {
            lamps,
            through: None,
        }
    }
}

/// A lamp that may light up a block of points.
struct Near<'a> {
    lamp: &'a Lamp,
    through: Option<usize>,
    /// What is left of its light on the way there, if that is the same everywhere.
    color: Option<Vec3>,
    last: Last,
}

/// What was in the way last.
#[derive(Clone, Copy, Default)]
struct Last {
    /// In `Scene::solid`.
    shape: Option<usize>,
    model: Option<models::Last>,
}

/// Where bounced light arrives.
struct View {
    spot: Vec3,
    /// Where the face looks, and where it seems to.
    plane: Vec3,
    normal: Vec3,
    is_lit: bool,
}

impl View {
    /// `rays` go upwards, and these away from the surface.
    fn ways(&self, rays: &[Vec3]) -> impl Iterator<Item = Vec3> {
        let Frame { right, up, normal } = Frame::new(self.normal);
        let plane = self.plane;
        rays.iter().map(move |ray| {
            let along = right * ray.x + up * ray.y + normal * ray.z;
            // On a curve, some would go into the flat face. They bounce off it.
            along - plane * (2.0 * plane.dot(along).min(0.0))
        })
    }

    /// The same for two that get the same light.
    fn key(&self) -> ([[u32; 3]; 3], bool) {
        let bits = [self.spot, self.plane, self.normal].map(|v| v.to_array().map(f32::to_bits));
        (bits, self.is_lit)
    }
}

/// The light on a piece, point by point.
pub type Lights = Vec<Vec3>;

pub struct Solver<'a> {
    scene: Scene<'a>,
    visibility: &'a Visibility,
    lamps: Vec<Lamp>,
    /// The light that can change.
    pub channels: Channels,
    /// The areas that light can get to. `None` for all of them.
    lit: Option<Areas>,
    /// Faces that are lamps, by shape and face, in order.
    shining: Vec<(usize, usize)>,
    effort: Effort,
    /// How much work `solve` is, as a few places of the map suggest.
    roughly: f32,
    /// By shape and face.
    of_face: Vec<Vec<OfFace>>,
    pub sheets: Vec<Sheet>,
    /// The corners that are drawn of each of them.
    pub outlines: Vec<Vec<Vec3>>,
}

impl<'a> Solver<'a> {
    /// Fails if the map is far too much work, which takes at most about a second.
    pub fn new(
        map: &'a Map,
        waters: &'a [Water],
        surfaces: &'a [Surface],
        quality: Quality,
        visibility: &'a Visibility,
    ) -> Result<Self, &'static str> {
        let mut scene = Scene::new(map, waters, surfaces);
        let (mut lamps, shining) =
            lamps::all(map, &scene.solid, &|texture| scene.surface(texture))?;
        scene.look(visibility);
        for ((brush, _), (_, shine)) in scene.pane_brushes.iter().zip(&mut scene.pane_colors) {
            // A small one is a lamp already.
            if shining.iter().any(|(lamp, _)| lamp == brush) {
                *shine = Vec3::ZERO;
            }
        }
        lamps.iter_mut().for_each(|lamp| lamp.look(visibility));
        let lit = lit(&scene, &lamps, visibility);
        let (switched, lamps): (_, Vec<Lamp>) =
            lamps.into_iter().partition(|lamp| lamp.switched.is_some());
        let mut solver = Self {
            lit,
            channels: Channels::new(switched, &scene.doors)?,
            scene,
            visibility,
            lamps,
            shining,
            effort: Effort::new(quality),
            roughly: 0.0,
            of_face: Vec::new(),
            sheets: Vec::new(),
            outlines: Vec::new(),
        };
        solver.space()?;
        solver.cut()?;
        Ok(solver)
    }

    /// Every channel, still without light.
    pub fn layers(&self) -> Vec<Layer> {
        let layer = |channel: &changing::Channel| Layer {
            lamp: channel.lamp,
            blocker: channel.door.map(|door| self.scene.doors[door].mover),
            patches: Vec::new(),
        };
        self.channels.list.iter().map(layer).collect()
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
        self.effort.spacing[0]
    }

    /// The sun, if there is one, and the other lamps.
    fn lamps(&self) -> (&[Lamp], &[Lamp]) {
        let suns = self.lamps.iter().take_while(|lamp| lamp.is_sun()).count();
        self.lamps.split_at(suns)
    }

    /// Tries a few places of the map to find out how much work it is, and puts
    /// the points as close together as that allows.
    fn space(&mut self) -> Result<(), &'static str> {
        let scene = &self.scene;
        let faces = || scene.faces();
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
        let (sun, others) = self.lamps();
        let (mut work, mut counts) = ([0u64; 3], [0; 3]);
        for (i, (brush, index, face)) in samples.into_iter().enumerate() {
            let sheet = self.sample(brush, index, face, i);
            let mut added = [0; 3];
            for (kind, points, lamps) in [(0, sheet.fine(), sun), (1, sheet.lamps, others)] {
                for rows in blocks(points.grid.first[1], points.grid.height) {
                    let columns = 0..points.grid.width;
                    let work = &mut added[kind];
                    self.direct_rows(&sheet, &points, lamps.into(), rows, columns, work);
                }
                counts[kind] += points.grid.count();
            }
            let grid = &sheet.bounced.grid;
            let at = i * 7919 % grid.count();
            let place = sheet.bounced.place(at % grid.width, at / grid.width);
            if let Some(view) = self.view(&sheet, place, &mut added[2]) {
                self.collect(&view, &rays, &|_, _, _| Vec3::ZERO, &mut added[2]);
            }
            counts[2] += 1;
            (work.iter_mut().zip(added)).for_each(|(work, added)| *work += added);
            if work.iter().sum::<u64>() > MAX_SAMPLE_WORK {
                break;
            }
        }
        // Of each point.
        let mut each = [0, 1, 2].map(|i| work[i] as f32 / counts[i].max(1) as f32);
        if !self.channels.is_empty() {
            // The same again for light that can change, or a bit more.
            each = each.map(|work| work * 2.0);
        }
        each[2] *= self.effort.bounces.iter().sum::<usize>() as f32 / rays.len() as f32;
        // A face of 1 by 1 metres with a spacing of 1 has 2 by 2 points.
        let points = |spacing: f32| -> f32 {
            let of_face = |face: &Face| (area(face).sqrt() / spacing + 1.5).powi(2);
            faces().map(|(_, _, face)| of_face(face)).sum()
        };
        let mut spacing = self.effort.spacing;
        for ((spacing, each), most) in spacing.iter_mut().zip(each).zip(self.effort.work) {
            while points(*spacing) > MAX_POINTS
                || points(*spacing) * each > most && *spacing * SQRT_2 < MAX_SPACING * 1.01
            {
                *spacing *= SQRT_2;
            }
        }
        if sun.is_empty() {
            spacing[0] = spacing[1];
        }
        for i in 1..3 {
            spacing[i] = spacing[i].max(spacing[0]);
        }
        let work: f32 = (spacing.iter().zip(each))
            .map(|(&spacing, each)| points(spacing) * each)
            .sum();
        // `check` finds out more exactly, but not for maps that are hopeless.
        if work > MAX_SOLVE_WORK as f32 * 2.0 {
            return Err(TOO_CROWDED);
        }
        self.roughly = work;
        self.effort.spacing = spacing;
        Ok(())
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
            under: None,
            corners: [-right - up, right - up, right + up, up - right]
                .map(|way| place + way)
                .into(),
        };
        Sheet::new(piece, face, [SAMPLE_SPACING; 3], self.visibility)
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
            let spacing = &mut self.effort.spacing;
            spacing.iter_mut().for_each(|spacing| *spacing *= SQRT_2);
            if spacing[0] > FAR {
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
        self.outlines = self.outlines();
        Ok(())
    }

    /// The corners of each sheet, and those of its neighbours on its edges. These can belong
    /// to other shapes, but only to those that always stay where they are from this one.
    fn outlines(&self) -> Vec<Vec<Vec3>> {
        let mut pieces: Vec<Piece> = self.sheets.iter().map(|s| s.piece.clone()).collect();
        let is_water = |piece: &Piece| self.scene.water(piece.brush).is_some();
        pieces::join(&mut pieces, |a, b| {
            a.mover == b.mover && is_water(a) == is_water(b)
        });
        let outlines = pieces.into_iter().zip(&self.sheets);
        outlines
            .map(|(joined, sheet)| match joined.corners.is_empty() {
                // Its neighbours meet without it, but it has light, so it stays.
                true => sheet.piece.corners.clone(),
                false => joined.corners,
            })
            .collect()
    }

    fn sheets_of(&self, parts: &[Piece]) -> Vec<Sheet> {
        let spacing = self.effort.spacing;
        let mut pieces = Vec::new();
        for part in parts {
            let frame = Frame::new(self.scene.face(part).plane.normal);
            let tiles = pieces::tiles(part.corners.clone(), &frame, spacing[0] * MAX_SIDE);
            pieces.extend(tiles.into_iter().map(|corners| Piece { corners, ..*part }));
        }
        pieces::join(&mut pieces, |a, b| a.brush == b.brush);
        pieces.retain(|piece| !piece.corners.is_empty());
        let sheet = |piece: Piece| {
            let face = self.scene.face(&piece);
            Sheet::new(piece, face, spacing, self.visibility)
        };
        pieces.into_iter().map(sheet).collect()
    }

    /// Fails if `solve` would be too much work. Some places on the sheets show that in less
    /// than a second. Adds the work of trying them to `work`.
    pub fn check(&self, work: &mut u64) -> Result<(), &'static str> {
        // It is never ten times as much, and someone may be waiting for a small map.
        if self.roughly < MAX_SOLVE_WORK as f32 / 10.0 {
            return Ok(());
        }
        let sheets = &self.sheets;
        let (sun, others) = self.lamps();
        let rays = spread::upwards(32);
        let collected = self.effort.bounces.iter().sum::<usize>() as f64 / rays.len() as f64;
        let edges = seams::Edges::new(sheets, self.spacing());
        // Light that can change is found in the same way again.
        let times = if self.channels.is_empty() { 1.0 } else { 2.0 };
        let direct = |lamps: &[Lamp], points: Coarse, sheet: &Sheet, i: usize, work: &mut u64| {
            if !self.may_light(lamps.into(), sheet) {
                return 0.0;
            }
            let Grid {
                first,
                width,
                height,
                ..
            } = points.grid;
            let around = |axis: usize, count: usize, at: usize| {
                let block = blocks(first[axis], count).find(|block| block.contains(&at));
                block.unwrap_or(0..count)
            };
            let (columns, rows) = (around(0, width, i % width), around(1, height, i / width));
            let count = columns.len() * rows.len();
            self.direct_rows(sheet, &points, lamps.into(), rows, columns, work);
            *work as f64 / count as f64 * times
        };
        let bounced = |sheet: &Sheet, i: usize, work: &mut u64| {
            let points = &sheet.bounced;
            let place = points.place(i % points.grid.width, i / points.grid.width);
            let Some(view) = self.view(sheet, place, work) else {
                return 0.0;
            };
            self.collect(&view, &rays, &|_, _, _| Vec3::ZERO, work);
            *work as f64 * collected * times * sheet.share(place, view.spot)
        };
        type Counts<'a> = &'a dyn Fn(&Sheet) -> usize;
        type Run<'a> = &'a dyn Fn(usize, usize, &mut u64) -> f64;
        let kinds: [(Counts, Run); 4] = [
            (&|_| 1, &|sheet, _, work| {
                edges.seams(sheet, work);
                *work as f64
            }),
            (&|sheet| sheet.grid.count(), &|sheet, i, work| {
                direct(sun, sheets[sheet].fine(), &sheets[sheet], i, work)
            }),
            (&|sheet| sheet.lamps.grid.count(), &|sheet, i, work| {
                direct(others, sheets[sheet].lamps, &sheets[sheet], i, work)
            }),
            (&|sheet| sheet.bounced.grid.count(), &|sheet, i, work| {
                bounced(&sheets[sheet], i, work)
            }),
        ];
        let mut left = MAX_SOLVE_WORK as f64;
        for (count, run) in kinds {
            left -= estimate(sheets.iter().map(count), left, run, work);
            if left < 0.0 {
                return Err(TOO_CROWDED);
            }
        }
        Ok(())
    }

    /// The light on every sheet, or `None` where it is covered, and what each channel adds.
    pub fn solve(
        &self,
        workers: &mut Workers,
    ) -> Result<(Vec<Option<Lights>>, Added), &'static str> {
        let (sun, others) = self.lamps();
        let seams = self.seams(workers)?;
        let mut direct = self.lamps_light(workers, Sheet::fine, sun.into(), 0.25)?;
        let mut shining = self.lamps_light(workers, |sheet| sheet.lamps, others.into(), 0.25)?;
        seams::close(&seams, &self.sheets, &mut shining, |sheet| sheet.lamps);
        for ((sheet, direct), shining) in self.sheets.iter().zip(&mut direct).zip(&shining) {
            if let (Some(direct), Some(shining)) = (direct, shining) {
                for (i, light) in direct.iter_mut().enumerate() {
                    *light += sheet.lamps.blend(shining, sheet.fine_place(i));
                }
            }
        }

        let changing = self.changing_direct(&direct, workers)?;
        let mut changing_bounced = vec![Vec::new(); self.sheets.len()];

        // Sheets next to each other share many of these places.
        let sheets = self.sheets.iter().enumerate();
        let coarse = sheets.flat_map(|(i, s)| (0..s.bounced.grid.height).map(move |y| (i, y)));
        let coarse: Vec<(usize, usize)> = coarse.collect();
        let views = workers.run(0.0, coarse.len(), |i, work| {
            let (sheet, y) = (&self.sheets[coarse[i].0], coarse[i].1);
            let places = (0..sheet.bounced.grid.width).map(|x| sheet.bounced.place(x, y));
            let row = places.map(|place| self.view(sheet, place, work));
            row.collect::<Vec<_>>()
        })?;
        let mut numbers = HashMap::new();
        let mut different = Vec::new();
        let numbers: Vec<Vec<Option<usize>>> = (views.iter())
            .map(|row| {
                let row = row.iter().map(|view| {
                    let view = view.as_ref()?;
                    Some(*numbers.entry(view.key()).or_insert_with(|| {
                        different.push(view);
                        different.len() - 1
                    }))
                });
                row.collect()
            })
            .collect();
        let mut bounced: Vec<Option<Lights>> = self.sheets.iter().map(|_| None).collect();
        let bounces = self.effort.bounces;
        for &count in bounces {
            let sent: Vec<Lights> = (self.sheets.iter().zip(&direct).zip(&bounced))
                .map(|((sheet, direct), bounced)| self.sent(sheet, direct, bounced))
                .collect();
            let added = self.added(&changing, &changing_bounced);
            let rays = spread::upwards(count);
            let share = 0.5 * count as f32 / bounces.iter().sum::<usize>() as f32;
            let found = workers.run(share, different.len(), |i, work| {
                let read = |brush, face, place| self.read(&sent, brush, face, place);
                self.collect(different[i], &rays, &read, work)
            })?;
            if !self.channels.is_empty() {
                let sent = Sent {
                    base: &sent,
                    added: &added,
                };
                let gathered = workers.run(0.0, different.len(), |i, work| {
                    self.gather(different[i], &rays, sent, work)
                })?;
                changing_bounced = self.changing_rows(&coarse, &numbers, &gathered);
            }
            let found = numbers.iter().map(|row| {
                let row = row.iter().map(|number| number.map(|number| found[number]));
                row.collect()
            });
            let found = found.collect();
            bounced = self.whole(coarse.iter().map(|(sheet, _)| *sheet), found, |sheet| {
                sheet.bounced.grid.width
            });
        }
        seams::close(&seams, &self.sheets, &mut bounced, |sheet| sheet.bounced);
        let ambient = self.scene.map.ambient;
        let lights = self.sheets.iter().zip(direct).zip(bounced);
        let lights = lights.map(|((sheet, direct), bounced)| {
            let mut lights = direct?;
            for (i, light) in lights.iter_mut().enumerate() {
                let bounced = bounced.as_ref();
                let bounced = bounced.map(|b| sheet.bounced.blend(b, sheet.fine_place(i)));
                *light += ambient + bounced.unwrap_or_default();
            }
            // As in lightmaps, where it is blended.
            Some(lights.into_iter().map(root).collect())
        });
        let mut lights: Vec<Option<Lights>> = lights.collect();
        seams::close(&seams, &self.sheets, &mut lights, Sheet::fine);
        for light in lights.iter_mut().flatten().flatten() {
            *light *= *light;
        }
        let added = self.changing_light(&lights, changing, &changing_bounced, &seams)?;
        Ok((lights, added))
    }

    /// The direct light of a few lights, whether the map has them or not, at every
    /// point of the sheets. Sheets that meet may differ a little there.
    pub fn lights_alone(
        &self,
        lights: &[Light],
        workers: &mut Workers,
    ) -> Result<Vec<Option<Lights>>, &'static str> {
        let lamp = |light| {
            let mut lamp = Lamp::new(light, &self.scene.solid, &mut workers.work);
            lamp.look(self.visibility);
            lamp
        };
        let lamps: Vec<Lamp> = lights.iter().map(lamp).collect();
        let found = self.lamps_light(workers, |sheet| sheet.lamps, lamps[..].into(), 0.25)?;
        let sheets = self.sheets.iter().zip(found);
        let fine = sheets.map(|(sheet, lights)| {
            let lights = lights?;
            let points = 0..sheet.grid.count();
            let blend = |i| sheet.lamps.blend(&lights, sheet.fine_place(i));
            Some(points.map(blend).collect())
        });
        Ok(fine.collect())
    }

    /// Everywhere that two sheets look like one surface.
    fn seams(&self, workers: &mut Workers) -> Result<Vec<Seam>, &'static str> {
        let edges = seams::Edges::new(&self.sheets, self.spacing());
        let found = workers.run(0.0, self.sheets.len(), |i, work| edges.seams(i, work))?;
        Ok(found.into_iter().flatten().collect())
    }

    /// The light of some lamps, directly from them, at some points of every sheet.
    fn lamps_light(
        &self,
        workers: &mut Workers,
        points: fn(&Sheet) -> Coarse,
        source: Source,
        share: f32,
    ) -> Result<Vec<Option<Lights>>, &'static str> {
        let sheets = self.sheets.iter().enumerate();
        let sheets = sheets.filter(|(_, sheet)| self.may_light(source, sheet));
        let parts = sheets.flat_map(|(i, sheet)| {
            let grid = points(sheet).grid;
            blocks(grid.first[1], grid.height).map(move |rows| (i, rows))
        });
        let parts: Vec<(usize, Range<usize>)> = parts.collect();
        let lights = workers.run(share, parts.len(), |i, work| {
            let (sheet, rows) = (&self.sheets[parts[i].0], parts[i].1.clone());
            let points = points(sheet);
            self.direct_rows(sheet, &points, source, rows, 0..points.grid.width, work)
        })?;
        let sheets = parts.iter().map(|(sheet, _)| *sheet);
        Ok(self.whole(sheets, lights, |sheet| points(sheet).grid.width))
    }

    /// Puts rows of these sheets together, and fills in the points that are covered.
    fn whole(
        &self,
        sheets: impl Iterator<Item = usize>,
        lights: Vec<Vec<Option<Vec3>>>,
        width: impl Fn(&Sheet) -> usize,
    ) -> Vec<Option<Lights>> {
        let mut all: Vec<Vec<Option<Vec3>>> = self.sheets.iter().map(|_| Vec::new()).collect();
        for (sheet, row) in sheets.zip(lights) {
            all[sheet].extend(row);
        }
        let sheets = all.into_iter().zip(&self.sheets);
        sheets
            .map(|(points, sheet)| fill(points, width(sheet)))
            .collect()
    }

    /// The direct light on some points of a sheet, in rows that are in the same
    /// blocks. Most lamps are either in view of a whole block or hidden from it. Only
    /// for the others, and for the sun, rays go to them from every point. Only blocks
    /// that start in `columns` get light.
    fn direct_rows(
        &self,
        sheet: &Sheet,
        points: &Coarse,
        source: Source,
        rows: Range<usize>,
        columns: Range<usize>,
        work: &mut u64,
    ) -> Vec<Option<Vec3>> {
        let Coarse { grid, step } = points;
        let reach = SPOT_REACH * *step as f32;
        let mut lights = vec![None; grid.width * rows.len()];
        let blocks = blocks(grid.first[0], grid.width);
        for columns in blocks.filter(|block| columns.contains(&block.start)) {
            let low = points.place(columns.start, rows.start) - reach;
            let high = points.place(columns.end - 1, rows.end - 1) + reach;
            let (min, max) = sheet.bounds(low, high);
            let solid = self
                .scene
                .solid
                .part(min - 2.0 * LIFT, max + 2.0 * LIFT, work);
            let mut near = self.lamps_near(sheet, &solid, source, [low, high], work);
            if near.is_empty() && source.is_added() {
                let block = rows
                    .clone()
                    .enumerate()
                    .flat_map(|(i, _)| columns.clone().map(move |x| i * grid.width + x));
                block.for_each(|i| lights[i] = Some(Vec3::ZERO));
                continue;
            }
            for (i, y) in rows.clone().enumerate() {
                for x in columns.clone() {
                    let place = points.place(x, y);
                    lights[i * grid.width + x] =
                        self.direct(sheet, &solid, place, reach, &mut near, work);
                }
            }
        }
        lights
    }

    /// The lamps that may light up what is between two places of a sheet.
    fn lamps_near<'b>(
        &self,
        sheet: &Sheet,
        solid: &Part,
        Source { lamps, through }: Source<'b>,
        [low, high]: [Vec2; 2],
        work: &mut u64,
    ) -> Vec<Near<'b>> {
        let (min, max) = sheet.bounds(low, high);
        *work += lamps.len() as u64 / 8;
        let normal = sheet.frame.normal;
        let lamps = lamps.iter();
        let lamps = lamps
            .filter(|lamp| lamp.may_reach(min - LIFT, max + LIFT, normal, sheet.distance))
            .filter(|lamp| lamp.is_seen(&sheet.areas))
            .filter(|lamp| self.scene.may_pass(through, lamp, min, max));
        let lamps: Vec<&Lamp> = lamps.collect();
        let places = spread::in_square().take(self.effort.block);
        let start = low - (high - low) * BEYOND;
        let size = (high - low) * (1.0 + 2.0 * BEYOND);
        let places = places.map(|p| sheet.position(start + p * size));
        let spots = match lamps.iter().all(|lamp| lamp.is_sun()) {
            true => Vec::new(),
            false => self.spots(sheet, solid, places, work),
        };
        let mut near: Vec<(Near, Vec3)> = Vec::new();
        let mut total = 0.0;
        for lamp in lamps {
            let mut last = Last::default();
            if lamp.is_sun() || spots.is_empty() {
                near.push((
                    Near {
                        lamp,
                        through,
                        color: None,
                        last,
                    },
                    Vec3::INFINITY,
                ));
                continue;
            }
            // How much light there would be with nothing in the way, and is.
            let (mut all, mut left) = (Vec3::ZERO, Vec3::ZERO);
            let mut even = None;
            let mut is_even = true;
            for (i, &spot) in spots.iter().cycle().take(self.effort.block).enumerate() {
                let point = i % lamp.count();
                let Some((light, from)) = lamp.at(spot, sheet.facing(spot), point) else {
                    continue;
                };
                let color = self.color(spot, from, through, &mut last, work);
                is_even &= *even.get_or_insert(color) == color;
                all += light;
                left += light * color;
            }
            if left == Vec3::ZERO {
                continue;
            }
            total += left.max_element();
            let color = (left / all.max(Vec3::splat(1e-9))).min(Vec3::ONE);
            let color = if is_even { even } else { Some(color) };
            near.push((
                Near {
                    lamp,
                    through,
                    color,
                    last,
                },
                if is_even { Vec3::ZERO } else { all },
            ));
        }
        for (near, all) in &mut near {
            if all.max_element() > total * FAINT {
                near.color = None;
            }
        }
        near.into_iter().map(|(near, _)| near).collect()
    }

    /// What is left of the light between a spot and a lamp.
    fn color(
        &self,
        spot: Vec3,
        from: Vec3,
        through: Option<usize>,
        last: &mut Last,
        work: &mut u64,
    ) -> Vec3 {
        *work += 1;
        let Scene { solid, models, .. } = &self.scene;
        let is_blocked = !self.scene.passes(spot, from, through, work)
            || solid.is_blocked_again(spot, from, &mut last.shape, work)
            || models.is_blocked(spot, from, &mut last.model, work);
        match is_blocked {
            true => Vec3::ZERO,
            false => self.scene.through(spot, from, work).0,
        }
    }

    /// Just above those places on a sheet that nothing covers.
    fn spots(
        &self,
        sheet: &Sheet,
        solid: &Part,
        places: impl Iterator<Item = Vec3>,
        work: &mut u64,
    ) -> Vec<Vec3> {
        let spots = places.filter_map(|p| sheet.spot(solid, &self.scene.blockers, p, work));
        let mut spots: Vec<Vec3> = spots.collect();
        spots.retain(|&spot| !self.scene.is_seam(&sheet.piece, spot, work));
        spots
    }

    /// The direct light on a point. `None` if it is covered.
    fn direct(
        &self,
        sheet: &Sheet,
        solid: &Part,
        place: Vec2,
        reach: f32,
        lamps: &mut [Near],
        work: &mut u64,
    ) -> Option<Vec3> {
        // Without light, only whether a point is covered matters.
        let count = if lamps.is_empty() { 1 } else { SPOTS };
        let around = spread::in_square().take(count);
        let around = around.map(|p| sheet.position(place + (p * 2.0 - 1.0) * reach));
        let spots = self.spots(sheet, solid, around, work);
        if spots.is_empty() {
            return None;
        }
        let normal = sheet.facing(sheet.position(place));
        let lamps = lamps.iter_mut();
        Some(
            lamps
                .map(|near| self.light_of(near, &spots, normal, work))
                .sum(),
        )
    }

    fn light_of(&self, near: &mut Near, spots: &[Vec3], normal: Vec3, work: &mut u64) -> Vec3 {
        let Near {
            lamp,
            through,
            color,
            last,
        } = near;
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
            let Some((light, from)) = lamp.at(spot, normal, i % lamp.count()) else {
                continue;
            };
            let color = color.unwrap_or_else(|| self.color(spot, from, *through, last, work));
            if color == Vec3::ZERO {
                closed += 1;
            } else {
                open += 1;
                sum += light * color;
            }
        }
        // A few of them take as long as comparing one shape.
        *work += count / 4;
        sum / count as f32
    }

    /// From where bounced light is seen for a place. `None` if it is covered.
    fn view(&self, sheet: &Sheet, place: Vec2, work: &mut u64) -> Option<View> {
        let (min, max) = sheet.bounds(place, place);
        let solid = self.scene.solid.part(min - LIFT, max + LIFT, work);
        let place = sheet.position(place);
        Some(View {
            spot: sheet.spot(&solid, &self.scene.blockers, place, work)?,
            plane: sheet.frame.normal,
            normal: sheet.facing(place),
            is_lit: self.is_lit(sheet),
        })
    }

    /// The light that arrives from everywhere but the lamps. `read` tells what
    /// a face sends out at a place.
    fn collect(
        &self,
        view: &View,
        rays: &[Vec3],
        read: &dyn Fn(usize, usize, Vec3) -> Vec3,
        work: &mut u64,
    ) -> Vec3 {
        let spot = view.spot;
        if !view.is_lit {
            return Vec3::ZERO;
        }
        let sum: Vec3 = (view.ways(rays))
            .map(|along| self.arriving(spot, along, true, read, work))
            .sum();
        sum / rays.len() as f32
    }

    /// The light that comes to a spot from one direction, without that of lamps. Models
    /// hide the sky if they cast shadows there.
    fn arriving(
        &self,
        spot: Vec3,
        along: Vec3,
        has_shadows: bool,
        read: &dyn Fn(usize, usize, Vec3) -> Vec3,
        work: &mut u64,
    ) -> Vec3 {
        let scene = &self.scene;
        let hit = scene.first(spot, along, work);
        let distance = hit.as_ref().map_or(FAR, |hit| hit.0);
        let place = spot + along * distance;
        let (color, shine) = scene.through(spot, place, work);
        // Only if it matters, because it takes a while.
        let is_sky = hit.is_none() && along.z > 0.0 && scene.map.sky != Vec3::ZERO;
        let light = match hit {
            None if is_sky => {
                let models = &scene.models;
                match has_shadows && models.is_blocked(spot, place, &mut None, work) {
                    true => Vec3::ZERO,
                    false => scene.map.sky,
                }
            }
            None => Vec3::ZERO,
            Some((_, brush)) => {
                let face =
                    brush.and_then(|brush| Some((brush, scene.face_hit(brush, along, place)?)));
                face.map_or(Vec3::ZERO, |(brush, face)| read(brush, face, place))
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

    /// Whether anything solid is between two points, closed doors included.
    pub fn is_blocked(&self, from: Vec3, to: Vec3, work: &mut u64) -> bool {
        self.scene.solid.is_blocked(from, to, work) || !self.scene.passes(from, to, None, work)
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
            let light = self.arriving(spot, ray, false, &read, work);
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
            self.add_lamp(spot, lamp, None, shadow, &mut cube, work);
        }
        cube
    }

    /// Adds the light of one lamp in the air. `through` is as in `Source`.
    fn add_lamp(
        &self,
        spot: Vec3,
        lamp: &Lamp,
        through: Option<usize>,
        shadow: usize,
        cube: &mut [Vec3; 6],
        work: &mut u64,
    ) {
        let scene = &self.scene;
        let count = shadow.min(lamp.count());
        let mut last = None;
        for point in 0..count {
            let sides = SIDES.map(|side| lamp.at(spot, side, point));
            let Some((_, from)) = sides.iter().flatten().next().copied() else {
                continue;
            };
            *work += 1;
            if scene.solid.is_blocked_again(spot, from, &mut last, work)
                || !scene.passes(spot, from, through, work)
            {
                continue;
            }
            let color = scene.through(spot, from, work).0 / count as f32;
            for (sum, side) in cube.iter_mut().zip(sides) {
                *sum += side.map_or(Vec3::ZERO, |(light, _)| light * color);
            }
        }
    }

    /// What a sheet sends out at every point for bounced light.
    fn sent(&self, sheet: &Sheet, direct: &Option<Lights>, bounced: &Option<Lights>) -> Lights {
        let Some(direct) = direct else {
            return Vec::new();
        };
        let surface = self.surface(sheet);
        let face = (sheet.piece.brush, sheet.piece.face);
        let shine = match self.shining.binary_search(&face) {
            Ok(_) => Vec3::ZERO, // A lamp already.
            // Its light would stay where it is now.
            Err(_) if sheet.piece.mover.is_some() => Vec3::ZERO,
            Err(_) => surface.shine(),
        };
        let light = self.reflected(sheet, direct, bounced.as_ref());
        light.into_iter().map(|light| light + shine).collect()
    }

    fn surface(&self, sheet: &Sheet) -> Surface {
        self.scene.surface(self.face(sheet).paint.texture)
    }

    /// What a sheet makes of the light that arrives, at every point for bounced light.
    fn reflected(&self, sheet: &Sheet, direct: &Lights, bounced: Option<&Lights>) -> Lights {
        let color = self.surface(sheet).color;
        let (grid, coarse) = (&sheet.grid, &sheet.bounced.grid);
        let step = sheet.bounced.step as i32;
        let points = (0..coarse.count()).map(|i| {
            let (x, y) = (i % coarse.width, i / coarse.width);
            // The points that it stands for, or else the nearest.
            let range = |axis: usize, at: usize, size: usize| {
                let start = (coarse.first[axis] + at as i32) * step - grid.first[axis];
                let last = size as i32 - 1;
                start.clamp(0, last)..=(start + step - 1).clamp(0, last)
            };
            let (columns, rows) = (range(0, x, grid.width), range(1, y, grid.height));
            let count = columns.clone().count() * rows.clone().count();
            let rows = rows.flat_map(|y| columns.clone().map(move |x| (x, y)));
            let sum: Vec3 = rows
                .map(|(x, y)| direct[y as usize * grid.width + x as usize])
                .sum();
            let light = sum / count as f32 + bounced.map_or(Vec3::ZERO, |b| b[i]);
            color * light
        });
        points.collect()
    }

    fn read(&self, sent: &[Lights], brush: usize, face: usize, place: Vec3) -> Vec3 {
        let found = self.find(sent, brush, face, place);
        found.map_or(Vec3::ZERO, |(sheet, point)| sent[sheet][point])
    }

    /// The sheet and the point there that stand for a place on a face.
    fn find(
        &self,
        sent: &[Lights],
        brush: usize,
        face: usize,
        place: Vec3,
    ) -> Option<(usize, usize)> {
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
            return None;
        }
        let sheet = &self.sheets[best.1];
        let grid = &sheet.bounced.grid;
        let at = (sheet.bounced.locate(sheet.place(place)) + 0.5).max(Vec2::ZERO);
        let x = (at.x as usize).min(grid.width - 1);
        let y = (at.y as usize).min(grid.height - 1);
        Some((best.1, y * grid.width + x))
    }
}

/// About how much work something is for all points of all sheets. `counts` are the points of
/// each sheet. `run` tries one, by sheet and position there, with a counter that starts at 0,
/// and returns its share. This stops early when it is surely more than `most`.
fn estimate(
    counts: impl Iterator<Item = usize>,
    most: f64,
    run: &dyn Fn(usize, usize, &mut u64) -> f64,
    work: &mut u64,
) -> f64 {
    let ends = counts.scan(0, |sum, count| {
        *sum += count;
        Some(*sum)
    });
    let ends: Vec<usize> = ends.collect();
    let all = ends.last().copied().unwrap_or(0);
    let (mut tried, mut found, mut sum) = (0, 0.0, 0.0);
    for i in 0..MAX_TRIES {
        let (round, part) = (i / TRIES, i % TRIES);
        if all == 0 || sum > most || part == 0 && tried > ENOUGH_WORK {
            break;
        }
        // Each round tries a point in every part of the map. Which one must not follow the
        // rows of a sheet, and is the same on every computer.
        let start = all * part / TRIES;
        let count = (all * (part + 1) / TRIES - start).max(1);
        let random = (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32;
        let at = start + random as usize % count;
        let sheet = ends.partition_point(|end| *end <= at);
        let first = sheet.checked_sub(1).map_or(0, |before| ends[before]);
        let mut added = 0;
        found += run(sheet, at - first, &mut added);
        tried += added;
        sum = found * all as f64 / ((round + 1) * TRIES) as f64;
    }
    *work += tried;
    sum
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
    let seen = map.brushes.iter().filter(|brush| !brush.unseen);
    let faces = seen.chain(waters).flat_map(Brush::faces);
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

/// Divides points into blocks, counted from the origin as in a grid that starts at
/// `first`, so that sheets next to each other have the same ones.
fn blocks(first: i32, count: usize) -> impl Iterator<Item = Range<usize>> {
    let mut start = 0;
    std::iter::from_fn(move || {
        let left = BLOCK - (first + start as i32).rem_euclid(BLOCK);
        let block = start..(start + left as usize).min(count);
        start = block.end;
        (!block.is_empty()).then_some(block)
    })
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

    /// A map in which samples miss most of the work at first. Counted work is the same on
    /// every computer, as seconds are not.
    #[test]
    fn a_crowded_map_is_refused_with_little_work() {
        let mut random = 1u64;
        let mut number = |low: f32, high: f32| {
            random = random
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            low + (random >> 40) as f32 / (1u64 << 24) as f32 * (high - low)
        };
        let mut text = String::from("isotope-map 1\nsky\nspawn at 0 0 0\n");
        for _ in 0..700 {
            let [x, y, z] = [50.0, 50.0, 10.0].map(|far| number(-far, far));
            let [a, b, c] = [x, y, z].map(|low| low + number(0.1, 20.0));
            let turn = number(0.0, 360.0);
            let shape = format!("cylinder min {x} {y} {z} max {a} {b} {c} top 0 sides 16");
            writeln!(text, "{shape} texture a turn {turn}").unwrap();
        }
        let map = map_text::parse(text.as_bytes()).unwrap();
        let visibility = Visibility::new(&map, &[]);
        let solver = Solver::new(&map, &[], &[], Quality::Full, &visibility).unwrap();
        let mut work = 0;
        assert_eq!(solver.check(&mut work), Err(TOO_CROWDED));
        assert!(work < MAX_SOLVE_WORK / 100, "{work}");
    }

    #[test]
    fn a_few_points_show_the_work_of_all() {
        // Every tenth sheet is large, and the points at its start are much more work.
        let count = |sheet: usize| if sheet.is_multiple_of(10) { 5000 } else { 3 };
        let each = |sheet: usize, i: usize| (1 + sheet % 7 + 20 * usize::from(i < 500)) as u64;
        let sheets = 0..1000;
        let all = sheets
            .clone()
            .flat_map(|sheet| (0..count(sheet)).map(move |i| (sheet, i)));
        let all = all.map(|(sheet, i)| each(sheet, i)).sum::<u64>() as f64;
        let run = |sheet: usize, i: usize, work: &mut u64| {
            *work += each(sheet, i);
            *work as f64
        };
        let mut work = 0;
        let found = estimate(sheets.clone().map(count), f64::MAX, &run, &mut work);
        assert!((found / all - 1.0).abs() < 0.1, "{found} instead of {all}");
        assert!((work as f64) < all / 100.0, "{work}");
        // It stops as soon as it is sure.
        let mut less = 0;
        assert!(estimate(sheets.map(count), all / 100.0, &run, &mut less) > all / 100.0);
        assert!(less < work / 10, "{less}");
        assert_eq!(estimate([0, 0].into_iter(), 1.0, &run, &mut work), 0.0);
    }
}
