// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The light that can change while the game runs: that of switched lamps, and what comes
//! through doors that block it where the map puts them.
//!
//! Each channel is light that comes and goes by itself. Everything else is calculated as
//! if the lamps were off and the doors closed. Light that has to pass two doors at once is
//! left out, because there would be a channel for every pair.

use super::{Lights, Scene, Solver, Source, View, fill, root};
use crate::lamps::{FAR, Lamp};
use crate::pieces::{self, Cuts};
use crate::seams::{self, Seam};
use crate::sheets::{Coarse, LIFT, Sheet};
use crate::workers::Workers;
use glam::Vec3;
use map_api::{Brush, Map};
use map_visibility::{Areas, Visibility};
use std::collections::{BTreeMap, HashMap};

/// Which points of a piece get some light.
type PointsOf = fn(&Sheet) -> Coarse;

/// Each of them is calculated by itself.
pub const MAX_LAYERS: usize = 256;
/// Points of lightmaps in all layers together. They take three bytes each in a file, and
/// four times as much while the light is calculated.
const MAX_ADDED: usize = 24 << 20;
const TOO_MUCH: &str = "lamps and doors change the light of too much surface. Let fewer of them \
                        reach the same places";

/// Fails if there are more points than that.
fn check(added: &Added) -> Result<(), &'static str> {
    let points = added.iter().flatten().map(|(_, lights)| lights.len());
    match points.sum::<usize>() > MAX_ADDED {
        true => Err(TOO_MUCH),
        false => Ok(()),
    }
}

/// The shapes of a mover that block light.
pub struct Door {
    /// Index into `Map::movers`.
    pub mover: usize,
    bounds: (Vec3, Vec3),
    /// The areas that can see it. `None` for all of them.
    seen: Option<Areas>,
}

/// The doors of a map, and their shapes: each with its position after those that never
/// move, and that of its door.
pub fn doors<'a>(
    map: &'a Map,
    see_through: &[bool],
) -> (Vec<Door>, Vec<(usize, &'a Brush, usize)>) {
    let (mut doors, mut shapes) = (Vec::new(), Vec::new());
    let mut first = map.brushes.len();
    for (mover, of_mover) in map.movers.iter().enumerate() {
        let brushes = of_mover
            .shadows
            .iter()
            .map(|&i| (first + i, &of_mover.brushes[i]));
        let blocking: Vec<_> = brushes
            .filter(|(_, brush)| map_visibility::hides(brush, see_through))
            .collect();
        first += of_mover.brushes.len();
        let bounds = blocking.iter().map(|(_, brush)| brush.bounds());
        let Some(bounds) = bounds.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else {
            continue;
        };
        shapes.extend(
            blocking
                .into_iter()
                .map(|(i, brush)| (i, brush, doors.len())),
        );
        doors.push(Door {
            mover,
            bounds,
            seen: None,
        });
    }
    (doors, shapes)
}

/// The doors between two points.
enum Crossed {
    None,
    One(usize),
    Several,
}

impl Scene<'_> {
    /// Finds the areas that can see each door.
    pub fn look(&mut self, visibility: &Visibility) {
        for (i, door) in self.doors.iter_mut().enumerate() {
            let shapes = self.blocker_brushes.iter().filter(|(.., of)| *of == i);
            let faces = shapes.flat_map(|(_, brush, _)| brush.faces());
            // Light comes out at its sides.
            let near = faces.map(|face| visibility.areas_of(face.corners()));
            let near = near.fold(Areas::default(), |all, areas| all.or(&areas));
            let near_areas = (0..visibility.areas()).filter(|&area| near.has(area));
            let seen = near_areas.fold(near, |all, area| all.or(visibility.visible(area)));
            door.seen = (near.count() > 0).then_some(seen);
        }
    }

    fn crossed(&self, from: Vec3, to: Vec3, work: &mut u64) -> Crossed {
        let mut crossed = Crossed::None;
        if !self.blockers.is_empty() {
            self.blockers.all(from, to, work, |shape| {
                let door = self.blocker_brushes[shape].2;
                crossed = match crossed {
                    Crossed::None => Crossed::One(door),
                    Crossed::One(other) if other == door => Crossed::One(door),
                    _ => Crossed::Several,
                };
            });
        }
        crossed
    }

    /// Whether light gets from one point to another through this door and no other, or
    /// without meeting any.
    pub fn passes(&self, from: Vec3, to: Vec3, through: Option<usize>, work: &mut u64) -> bool {
        match through {
            None => self.blockers.is_empty() || !self.blockers.is_blocked(from, to, work),
            Some(door) => {
                matches!(self.crossed(from, to, work), Crossed::One(only) if only == door)
            }
        }
    }

    /// Whether light of a lamp may go through a door to what is in a box.
    pub fn may_pass(&self, through: Option<usize>, lamp: &Lamp, min: Vec3, max: Vec3) -> bool {
        through.is_none_or(|door| lamp.may_pass(self.doors[door].bounds, (min, max)))
    }

    /// Cuts the parts of a face where doors stand on it, so that light is not blended from
    /// one side to the other. Each part comes with the door on it.
    pub fn under_doors(
        &self,
        parts: Vec<Vec<Vec3>>,
        normal: Vec3,
        cuts: &mut Cuts,
    ) -> Vec<(Vec<Vec3>, Option<usize>)> {
        let mut covered = Vec::new();
        let mut open = parts;
        for (_, brush, door) in &self.blocker_brushes {
            let (low, high) = brush.bounds();
            let is_near = |part: &Vec<Vec3>| {
                let (min, max) = pieces::bounds(part);
                let (low, high) = (low - pieces::TOUCH, high + pieces::TOUCH);
                min.cmple(high).all() && max.cmpge(low).all()
            };
            if !open.iter().any(is_near) {
                continue;
            }
            let Some(sides) = pieces::covered(brush, open[0][0], normal) else {
                continue;
            };
            let under = open.iter().map(|part| pieces::inside(part, &sides));
            let under = under.filter(|part| pieces::area(part, normal) > 0.0);
            covered.extend(under.map(|part| (part, Some(*door))));
            open = pieces::outside(open, &sides, normal, cuts);
        }
        open.into_iter()
            .map(|part| (part, None))
            .chain(covered)
            .collect()
    }
}

impl Source<'_> {
    /// Whether it is light that can change.
    pub fn is_added(&self) -> bool {
        self.through.is_some() || self.lamps.iter().any(|lamp| lamp.switched.is_some())
    }
}

/// Light that comes and goes by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Channel {
    /// A position in `Map::switched`, or `None` for all light that can't be switched.
    pub lamp: Option<usize>,
    /// A position in `Scene::doors` if it comes through that door.
    pub door: Option<usize>,
}

pub struct Channels {
    pub list: Vec<Channel>,
    numbers: HashMap<Channel, usize>,
    /// By who can change them.
    lamps: BTreeMap<usize, Vec<Lamp>>,
}

impl Channels {
    /// `switched` are the lamps that can change.
    pub fn new(switched: Vec<Lamp>, doors: &[Door]) -> Result<Self, &'static str> {
        let mut lamps: BTreeMap<usize, Vec<Lamp>> = BTreeMap::new();
        for lamp in switched {
            lamps
                .entry(lamp.switched.unwrap_or_default())
                .or_default()
                .push(lamp);
        }
        let of_lamps = lamps.keys().map(|&lamp| Channel {
            lamp: Some(lamp),
            door: None,
        });
        let mut list: Vec<Channel> = of_lamps.collect();
        // What only bounces to a door from a lamp that is too far away is left out.
        for (door, Door { bounds, .. }) in doors.iter().enumerate() {
            let near = lamps.iter().filter(|(_, lamps)| {
                lamps
                    .iter()
                    .any(|lamp| lamp.may_reach_box(bounds.0, bounds.1))
            });
            let near = near.map(|(&lamp, _)| Some(lamp));
            list.extend([None].into_iter().chain(near).map(|lamp| Channel {
                lamp,
                door: Some(door),
            }));
        }
        if list.len() > MAX_LAYERS {
            return Err("the map has too many lamps and doors that change the light");
        }
        let numbers = list.iter().enumerate().map(|(i, &channel)| (channel, i));
        Ok(Self {
            numbers: numbers.collect(),
            list,
            lamps,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

/// For each sheet, the channels that reach it and their light.
pub type Added = Vec<Vec<(usize, Lights)>>;

/// What every sheet sends out, at the points for bounced light.
#[derive(Clone, Copy)]
pub struct Sent<'a> {
    pub base: &'a [Lights],
    pub added: &'a Added,
}

impl Solver<'_> {
    /// Whether any light may reach a sheet.
    pub(super) fn may_light(&self, source: Source, sheet: &Sheet) -> bool {
        let Source { lamps, through } = source;
        if !source.is_added() {
            return true;
        }
        let door = through.and_then(|door| self.scene.doors[door].seen.as_ref());
        let (min, max) = pieces::bounds(&sheet.piece.corners);
        let (min, max) = (min - LIFT, max + LIFT);
        door.is_none_or(|seen| seen.overlaps(&sheet.areas))
            && lamps.iter().any(|lamp| {
                lamp.may_reach(min, max, sheet.frame.normal, sheet.distance)
                    && lamp.is_seen(&sheet.areas)
                    && self.scene.may_pass(through, lamp, min, max)
            })
    }

    /// Whether a sheet can show a channel. A door is not there while light comes through.
    fn shows(&self, sheet: &Sheet, channel: usize) -> bool {
        let door = self.channels.list[channel].door;
        door.is_none_or(|door| sheet.piece.mover != Some(self.scene.doors[door].mover))
    }

    /// The light straight from the lamps. `direct` is that of all that never changes.
    pub(super) fn changing_direct(
        &self,
        direct: &[Option<Lights>],
        workers: &mut Workers,
    ) -> Result<Added, &'static str> {
        let mut added = vec![Vec::new(); self.sheets.len()];
        let (sun, others) = self.lamps();
        for (number, channel) in self.channels.list.iter().enumerate() {
            let switched = channel.lamp.map(|lamp| &self.channels.lamps[&lamp][..]);
            let sources: [(PointsOf, &[Lamp]); 2] = match switched {
                Some(lamps) => [(Sheet::fine, &[]), (|sheet| sheet.lamps, lamps)],
                None => [(Sheet::fine, sun), (|sheet| sheet.lamps, others)],
            };
            let mut found: Vec<Option<Lights>> = vec![None; self.sheets.len()];
            for (points, lamps) in sources.into_iter().filter(|(_, lamps)| !lamps.is_empty()) {
                let source = Source {
                    lamps,
                    through: channel.door,
                };
                let lights = self.lamps_light(workers, points, source, 0.0)?;
                for ((sheet, lights), found) in self.sheets.iter().zip(lights).zip(&mut found) {
                    let lights = lights.filter(|l| l.iter().any(|light| *light != Vec3::ZERO));
                    let Some(lights) = lights else {
                        continue;
                    };
                    let found = found.get_or_insert_with(|| vec![Vec3::ZERO; sheet.grid.count()]);
                    for (i, light) in found.iter_mut().enumerate() {
                        *light += points(sheet).blend(&lights, sheet.fine_place(i));
                    }
                }
            }
            for (i, found) in found.into_iter().enumerate() {
                let is_shown = direct[i].is_some() && self.shows(&self.sheets[i], number);
                added[i].extend(found.filter(|_| is_shown).map(|lights| (number, lights)));
            }
            check(&added)?;
        }
        Ok(added)
    }

    /// What every sheet sends out of it.
    pub(super) fn added(&self, direct: &Added, bounced: &Added) -> Added {
        let sheets = self.sheets.iter().zip(direct).zip(bounced);
        let sent = sheets.map(|((sheet, direct), bounced)| {
            let dark = vec![Vec3::ZERO; sheet.grid.count()];
            let sent = channels(direct, bounced).into_iter().map(|channel| {
                let (direct, bounced) = (light(direct, channel), light(bounced, channel));
                (
                    channel,
                    self.reflected(sheet, direct.unwrap_or(&dark), bounced),
                )
            });
            sent.collect()
        });
        sent.collect()
    }

    /// The same for what `solve` returned.
    pub fn added_at_last(&self, lights: &Added) -> Added {
        self.added(lights, &vec![Vec::new(); self.sheets.len()])
    }

    /// The light that arrives at a place from everywhere but the lamps, by channel.
    pub(super) fn gather(
        &self,
        view: &View,
        rays: &[Vec3],
        sent: Sent,
        work: &mut u64,
    ) -> Vec<(usize, Vec3)> {
        if !view.is_lit {
            return Vec::new();
        }
        let mut sums = vec![Vec3::ZERO; self.channels.list.len()];
        for along in view.ways(rays) {
            self.arriving_added(view.spot, along, true, sent, work, |channel, light| {
                sums[channel] += light;
            });
        }
        let sums = sums.into_iter().enumerate();
        let sums = sums.filter(|(_, sum)| *sum != Vec3::ZERO);
        sums.map(|(channel, sum)| (channel, sum / rays.len() as f32))
            .collect()
    }

    /// As `arriving`, for the light that can change.
    fn arriving_added(
        &self,
        spot: Vec3,
        along: Vec3,
        has_shadows: bool,
        sent: Sent,
        work: &mut u64,
        mut add: impl FnMut(usize, Vec3),
    ) {
        let scene = &self.scene;
        let hit = scene.solid.first(spot, along, FAR, work);
        let place = spot + along * hit.as_ref().map_or(FAR, |hit| hit.distance);
        let crossed = scene.crossed(spot, place, work);
        // The sheet and the point there that the line comes from.
        let find = |brush: usize, place: Vec3| {
            let face = scene.face_hit(brush, along, place)?;
            self.find(sent.base, brush, face, place)
        };
        if !matches!(crossed, Crossed::None)
            && let Some((distance, Some(brush))) = scene.first(spot, along, work)
        {
            // The closed door, in the light of lamps that can change.
            let place = spot + along * distance;
            if let Some((sheet, point)) = find(brush, place) {
                let (color, _) = scene.through(spot, place, work);
                for (channel, lights) in &sent.added[sheet] {
                    add(*channel, lights[point] * color);
                }
            }
        }
        let through = match crossed {
            Crossed::None => None,
            Crossed::One(door) => Some(door),
            Crossed::Several => return,
        };
        let number = |lamp, door| self.channels.numbers.get(&Channel { lamp, door }).copied();
        let always = through.and_then(|door| number(None, Some(door)));
        if let Some(channel) = always {
            let (_, shine) = scene.through(spot, place, work);
            if shine != Vec3::ZERO {
                // What shines in front of the door is seen while it is closed too.
                let door = scene.first(spot, along, work);
                let door = spot + along * door.map_or(0.0, |(distance, _)| distance);
                add(channel, shine - scene.through(spot, door, work).1);
            }
        }
        let Some(hit) = hit else {
            let sky = scene.map.sky;
            if let Some(channel) = always
                && along.z > 0.0
                && sky != Vec3::ZERO
                && !(has_shadows && scene.models.is_blocked(spot, place, &mut None, work))
            {
                add(channel, sky * scene.through(spot, place, work).0);
            }
            return;
        };
        let Some((sheet, point)) = find(scene.solid_brushes[hit.brush].0, place) else {
            return;
        };
        if always.is_none() && sent.added[sheet].is_empty() {
            return;
        }
        let (color, _) = scene.through(spot, place, work);
        if let Some(channel) = always {
            add(channel, sent.base[sheet][point] * color);
        }
        for (channel, lights) in &sent.added[sheet] {
            let Channel { lamp, door } = self.channels.list[*channel];
            let channel = match (through, door) {
                (None, _) => Some(*channel),
                (Some(_), None) => number(lamp, through),
                (Some(through), Some(door)) => (through == door).then_some(*channel),
            };
            if let Some(channel) = channel {
                add(channel, lights[point] * color);
            }
        }
    }

    /// Puts what `gather` found together for each sheet. `coarse` are its sheets and rows,
    /// and `numbers` say for each point of a row what was found there.
    pub(super) fn changing_rows(
        &self,
        coarse: &[(usize, usize)],
        numbers: &[Vec<Option<usize>>],
        found: &[Vec<(usize, Vec3)>],
    ) -> Added {
        let mut points: Vec<Vec<Option<usize>>> = vec![Vec::new(); self.sheets.len()];
        for ((sheet, _), row) in coarse.iter().zip(numbers) {
            points[*sheet].extend(row);
        }
        let sheets = self.sheets.iter().zip(points);
        let sheets = sheets.map(|(sheet, points)| {
            let here = points.iter().flatten().flat_map(|&point| &found[point]);
            let mut channels: Vec<usize> = here.map(|(channel, _)| *channel).collect();
            channels.sort_unstable();
            channels.dedup();
            channels.retain(|&channel| self.shows(sheet, channel));
            let light = |channel: usize, point: usize| {
                let found = found[point].iter().find(|(other, _)| *other == channel);
                found.map_or(Vec3::ZERO, |(_, light)| *light)
            };
            let lights = channels.into_iter().filter_map(|channel| {
                let points = points
                    .iter()
                    .map(|point| point.map(|point| light(channel, point)));
                Some((channel, fill(points.collect(), sheet.bounced.grid.width)?))
            });
            lights.collect()
        });
        sheets.collect()
    }

    /// Everything together, at all points. `lights` is what never changes.
    pub(super) fn changing_light(
        &self,
        lights: &[Option<Lights>],
        direct: Added,
        bounced: &Added,
        seams: &[Seam],
    ) -> Result<Added, &'static str> {
        let mut all = vec![Vec::new(); self.sheets.len()];
        for number in 0..self.channels.list.len() {
            let sheets = self
                .sheets
                .iter()
                .zip(lights)
                .zip(direct.iter().zip(bounced));
            let found = sheets.map(|((sheet, lights), (direct, bounced))| {
                lights.as_ref()?;
                let (direct, bounced) = (light(direct, number), light(bounced, number));
                if direct.is_none() && bounced.is_none() {
                    return None;
                }
                let point = |i: usize| {
                    let direct = direct.map_or(Vec3::ZERO, |lights| lights[i]);
                    let blend = |lights: &Lights| sheet.bounced.blend(lights, sheet.fine_place(i));
                    root(direct + bounced.map_or(Vec3::ZERO, blend))
                };
                Some((0..sheet.grid.count()).map(point).collect())
            });
            let mut found: Vec<Option<Lights>> = found.collect();
            seams::close(seams, &self.sheets, &mut found, Sheet::fine);
            for (all, lights) in all.iter_mut().zip(found) {
                let lights = lights.map(|l| l.into_iter().map(|light| light * light));
                all.extend(lights.map(|lights| (number, lights.collect())));
            }
            check(&all)?;
        }
        Ok(all)
    }

    /// As `around`, for the light that can change.
    pub fn around_added(
        &self,
        spot: Vec3,
        rays: &[Vec3],
        shadow: usize,
        sent: Sent,
        work: &mut u64,
    ) -> Vec<(usize, [Vec3; 6])> {
        let mut cubes = vec![[Vec3::ZERO; 6]; self.channels.list.len()];
        // As many go to each side, because they come in pairs.
        for &ray in rays {
            let shares = crate::SIDES.map(|side| side.dot(ray).max(0.0));
            self.arriving_added(spot, ray, false, sent, work, |channel, light| {
                for (sum, share) in cubes[channel].iter_mut().zip(shares) {
                    *sum += light * share;
                }
            });
        }
        for (i, side) in crate::SIDES.into_iter().enumerate() {
            let count: f32 = rays.iter().map(|ray| side.dot(*ray).max(0.0)).sum();
            cubes.iter_mut().for_each(|cube| cube[i] /= count.max(1.0));
        }
        for (cube, channel) in cubes.iter_mut().zip(&self.channels.list) {
            let lamps = match channel.lamp {
                Some(lamp) => &self.channels.lamps[&lamp],
                None => &self.lamps,
            };
            let lamps = lamps.iter().filter(|lamp| lamp.reaches(spot));
            for lamp in lamps.filter(|lamp| self.scene.may_pass(channel.door, lamp, spot, spot)) {
                self.add_lamp(spot, lamp, channel.door, shadow, cube, work);
            }
        }
        let cubes = cubes.into_iter().enumerate();
        cubes
            .filter(|(_, cube)| cube.iter().any(|light| *light != Vec3::ZERO))
            .collect()
    }
}

fn light(of: &[(usize, Lights)], channel: usize) -> Option<&Lights> {
    let found = of.iter().find(|(other, _)| *other == channel);
    found.map(|(_, lights)| lights)
}

/// Those of both, in order.
fn channels(a: &[(usize, Lights)], b: &[(usize, Lights)]) -> Vec<usize> {
    let mut channels: Vec<usize> = a.iter().chain(b).map(|(channel, _)| *channel).collect();
    channels.sort_unstable();
    channels.dedup();
    channels
}
