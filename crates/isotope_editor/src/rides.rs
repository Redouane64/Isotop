// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the shapes of entities can go, without running the game, and where something that
//! follows a path would go through a shape that never moves.

use crate::maps::rounded;
use glam::{Quat, Vec3};
use map_api::{Brush, Map};
use paths::{Path, Paths};
use physics_api::{Follow, Motion, Pose, Way};
use project::Warning;
use std::collections::BTreeMap;
use world::World;

/// How far apart the places are at which a path is tried, in metres.
const STEP: f64 = 0.25;
/// Longer paths are tried at places further apart.
const MAX_STEPS: f64 = 4000.0;
/// How deep a shape can be in another one before it counts, in metres. Wheels touch
/// their rails, and a long train cuts a little into the top of a hill.
const GAP: f32 = 0.05;
/// What lies along the path and is not higher than this above the lowest part of the
/// train is its rails.
const RAILS: f32 = 0.25;
const MAX_HITS: usize = 20;
/// Keeps a hostile map from taking forever. In numbers that are compared, so less than a second.
const MAX_WORK: usize = 300_000_000;

/// Where an entity can go, with all that moves along with it.
#[derive(Clone)]
pub struct Ride {
    /// Index into `Map::entities`.
    pub entity: usize,
    /// Indices into `Map::movers`, and how they move.
    moves: Vec<(usize, Motion)>,
}

impl Ride {
    /// The share of the way at which everything is where the map puts it.
    pub fn home(&self) -> f64 {
        match self.follow() {
            Some(f) if f.from != f.to => ((f.home - f.from) / (f.to - f.from)).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    /// Where each of these movers is at a share of the way.
    pub fn poses(&self, share: f64, paths: &Paths) -> Vec<(usize, Pose)> {
        let moves = self.moves.iter();
        moves
            .map(|(mover, motion)| (*mover, motion.at_share(share, paths)))
            .collect()
    }

    /// How the first one follows its path, if it does.
    pub fn follow(&self) -> Option<Follow> {
        match self.moves.first()?.1.way() {
            Way::Follow(follow) => Some(follow),
            _ => None,
        }
    }

    /// The outlines of everything that moves, where it is then.
    pub fn outlines(&self, share: f64, paths: &Paths, map: &Map) -> Vec<[Vec3; 2]> {
        let mut lines = Vec::new();
        for (mover, pose) in self.poses(share, paths) {
            for face in map.solids_of(mover).flat_map(Brush::faces) {
                let corners = face.corners();
                let next = corners.iter().cycle().skip(1);
                let ends = corners.iter().zip(next);
                lines.extend(ends.map(|(a, b)| [*a, *b].map(|p| pose.apply(p))));
            }
        }
        lines
    }
}

/// Of each entity that can go somewhere. `world` is made of `map`.
pub fn rides(world: &World, map: &Map) -> Vec<Ride> {
    let mover = |id| world.body(id).ok().map(|body| body.mover);
    let ids = world.ids().filter_map(|id| Some((id, mover(id)?)));
    let rides = ids.filter_map(|(id, first)| {
        let tour = world.tour(id).ok()?.into_iter();
        let moves: Vec<_> = tour
            .filter_map(|(id, motion)| Some((mover(id)?, motion)))
            .collect();
        let goes = moves.iter().any(|(_, motion)| motion.leads_away());
        goes.then(|| Ride {
            entity: map.movers[first].entity,
            moves,
        })
    });
    rides.collect()
}

/// A piece of a path where something goes through a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// Index into `Map::entities`: what goes through it.
    pub entity: usize,
    /// Index into `Map::paths`.
    pub path: usize,
    /// Distances on the path, in metres. The second can be past the end of a closed one.
    pub from: f64,
    pub to: f64,
    /// Of the shape or model, if the file has lines.
    line: Option<usize>,
    /// Where it begins on the path.
    pub place: Vec3,
}

impl Hit {
    /// What it goes through, and where on its path.
    pub fn summary(&self) -> String {
        let shape = match self.line {
            Some(line) => format!("the shape on line {line}"),
            None => "a shape".into(),
        };
        format!(
            "goes through {shape} from {:.1} m to {:.1} m on its path",
            self.from, self.to
        )
    }

    fn warning(&self, file: &str, map: &Map) -> Warning {
        let (entity, path) = (&map.entities[self.entity], &map.paths[self.path]);
        let [x, y, z] = rounded(self.place);
        Warning {
            file: file.into(),
            line: entity.line,
            message: format!(
                "the {} {} {:?}, first near {x} {y} {z}",
                entity.type_name,
                self.summary(),
                path.name,
            ),
            fix: Some("make room there, or bend the path around it".into()),
        }
    }

    /// The piece of the path, as short lines.
    pub fn lines(&self, path: &Path) -> Vec<[Vec3; 2]> {
        // So that one that was hit at a single place can be seen too.
        let (from, to) = (self.from - STEP / 2.0, self.to + STEP / 2.0);
        let count = ((to - from) / STEP).ceil().clamp(1.0, MAX_STEPS) as usize;
        let at = |i: usize| path.at(from + (to - from) * i as f64 / count as f64).place;
        (0..count).map(|i| [at(i), at(i + 1)]).collect()
    }
}

/// What was found along all paths.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// There are more, or not every place was tried.
    pub is_cut: bool,
}

impl Found {
    pub fn warnings(&self, file: &str, map: &Map) -> Vec<Warning> {
        let hits = self.hits.iter().map(|hit| hit.warning(file, map));
        let rest = self.is_cut.then(|| Warning {
            file: file.into(),
            line: None,
            message: "this check has stopped here, so trains can go through more \
                      shapes than these"
                .into(),
            fix: None,
        });
        hits.chain(rest).collect()
    }
}

/// Where trains would go through shapes that never move, other than their own rails.
pub fn hits(map: &Map, rides: &[Ride]) -> Found {
    let (mut found, mut work) = (Found::default(), MAX_WORK);
    let paths = map.numbered_paths();
    let still = map.models.iter().filter(|model| model.mover.is_none());
    let still = map
        .brushes
        .iter()
        .chain(still.flat_map(|model| &model.brushes));
    let still: Vec<_> = still.map(|brush| (brush.line, Solid::of(brush))).collect();
    for ride in rides {
        for &(mover, motion) in &ride.moves {
            let Way::Follow(follow) = motion.way() else {
                continue;
            };
            let Some(path) = paths.get(follow.path) else {
                continue;
            };
            let train: Vec<_> = map.solids_of(mover).map(Solid::of).collect();
            let (home, _) = follow.touch(follow.home, path);
            let lowest = train.iter().map(|solid| solid.min.z);
            let rails = lowest.fold(f32::MAX, f32::min) - home.z + RAILS;
            let is_rail = |(line, solid): &&(Option<usize>, Solid)| {
                let own = line.and_then(|line| map.followed_by(line));
                let is_own = own.is_some_and(|own| own.path == *path);
                is_own && solid.height_above(path) <= rails
            };
            let walls: Vec<_> = still.iter().filter(|wall| !is_rail(wall)).collect();
            let way = follow.to - follow.from;
            let steps = (way.abs() / STEP).ceil().clamp(1.0, MAX_STEPS);
            // By the line of the shape: the last hit, which goes on while the next place
            // is inside too.
            let mut open: BTreeMap<Option<usize>, (usize, usize)> = BTreeMap::new();
            for step in 0..=steps as usize {
                let share = step as f64 / steps;
                let pose = motion.at_share(share, &paths);
                for solid in train.iter().map(|solid| solid.moved(pose)) {
                    for (line, wall) in &walls {
                        if open.get(line).is_some_and(|(_, last)| *last == step) {
                            continue;
                        }
                        let Some(left) = work.checked_sub(solid.work(wall)) else {
                            found.is_cut = true;
                            return found;
                        };
                        work = left;
                        if !solid.is_in(wall) {
                            continue;
                        }
                        let at = follow.from + way * share;
                        if let Some((hit, last)) = open.get_mut(line)
                            && *last + 1 == step
                        {
                            (found.hits[*hit].to, *last) = (at, step);
                            continue;
                        }
                        if found.hits.len() == MAX_HITS {
                            found.is_cut = true;
                            return found;
                        }
                        open.insert(*line, (found.hits.len(), step));
                        let at = match path.is_closed() {
                            true => at.rem_euclid(path.length()),
                            false => at,
                        };
                        found.hits.push(Hit {
                            entity: map.movers[mover].entity,
                            path: follow.path.into(),
                            from: at,
                            to: at,
                            line: *line,
                            place: path.at(at).place,
                        });
                    }
                }
            }
        }
    }
    found
}

/// What matters of a convex shape to find out whether it is in another one.
struct Solid {
    min: Vec3,
    max: Vec3,
    corners: Vec<Vec3>,
    normals: Vec<Vec3>,
    /// The directions of its edges. Opposite ones are the same.
    edges: Vec<Vec3>,
}

impl Solid {
    fn of(brush: &Brush) -> Self {
        let (min, max) = brush.bounds();
        let (mut corners, mut edges) = (Vec::new(), Vec::<Vec3>::new());
        for face in brush.faces() {
            let next = face.corners().iter().cycle().skip(1);
            for (&a, &b) in face.corners().iter().zip(next) {
                if !corners.contains(&a) {
                    corners.push(a);
                }
                let edge = (b - a).normalize_or_zero();
                if !edges.iter().any(|other| other.dot(edge).abs() > 0.9999) {
                    edges.push(edge);
                }
            }
        }
        Self {
            min,
            max,
            corners,
            normals: brush.faces().iter().map(|face| face.plane.normal).collect(),
            edges,
        }
    }

    fn moved(&self, pose: Pose) -> Self {
        let turn: Quat = pose.turn();
        let turned = |all: &[Vec3]| all.iter().map(|way| turn * *way).collect();
        let corners: Vec<_> = self.corners.iter().map(|p| pose.apply(*p)).collect();
        let ends = |(min, max): (Vec3, Vec3), p: &Vec3| (min.min(*p), max.max(*p));
        let (min, max) = corners.iter().fold((Vec3::MAX, Vec3::MIN), ends);
        Self {
            min,
            max,
            corners,
            normals: turned(&self.normals),
            edges: turned(&self.edges),
        }
    }

    /// How far its highest corner is above the path there.
    fn height_above(&self, path: &Path) -> f32 {
        let heights = self.corners.iter();
        let heights = heights.map(|p| p.z - path.at(path.nearest(*p)).place.z);
        heights.fold(f32::MIN, f32::max)
    }

    fn is_near(&self, other: &Self) -> bool {
        self.min.cmple(other.max).all() && other.min.cmple(self.max).all()
    }

    /// How many numbers `is_in` compares at most.
    fn work(&self, other: &Self) -> usize {
        if !self.is_near(other) {
            return 1;
        }
        let ways = self.normals.len() + other.normals.len() + self.edges.len() * other.edges.len();
        ways * (self.corners.len() + other.corners.len())
    }

    /// Whether it is deeper in the other one than `GAP`.
    fn is_in(&self, other: &Self) -> bool {
        // They are apart if they are along the normal of some face or across two edges.
        let along = |way: Vec3| {
            let range = |corners: &[Vec3]| {
                let heights = corners.iter().map(|p| p.dot(way));
                heights.fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(h), b.max(h)))
            };
            let (a, b) = (range(&self.corners), range(&other.corners));
            (a.1 - b.0).min(b.1 - a.0)
        };
        let normals = self.normals.iter().chain(&other.normals).copied();
        let across = self.edges.iter().flat_map(|a| {
            let edges = other.edges.iter();
            edges.filter_map(|b| Some(a.cross(*b)).filter(|way| way.length() > 1e-3))
        });
        let across = across.map(Vec3::normalize);
        self.is_near(other) && normals.chain(across).all(|way| along(way) > GAP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::TICK;

    /// A wagon of 2 m on a straight path along X, 20 m long, and around a corner.
    const LINE: &str = "path line  at 0 0 0  at 20 0 0 radius 4  at 20 20 0\n\
        box min 1 -0.5 0.2 max 3 0.5 1.5 texture a entity train\n\
        entity train name train path line axles 1\n";

    fn tried(lines: &str) -> Found {
        let map = format!("isotope-map 1\nspawn at 0 0 9\n{lines}");
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        let mut world = World::new(registry.take().unwrap(), TICK);
        assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
        hits(&map, &rides(&world, &map))
    }

    fn found(lines: &str) -> Vec<(f64, f64, Option<usize>)> {
        let found = tried(lines);
        assert!(!found.is_cut);
        let hits = found.hits.iter();
        hits.map(|hit| (hit.from, hit.to, hit.line)).collect()
    }

    #[test]
    fn a_wall_on_the_way_is_found_from_where_the_train_touches_it() {
        assert_eq!(found(LINE), []);
        let wall = "box min 10 -2 0 max 10.5 2 3 texture a";
        let [(from, to, line)] = found(&format!("{LINE}{wall}"))[..] else {
            panic!();
        };
        // Its front is 1 m ahead of its middle, and its back 1 m behind.
        assert!((from - 9.0).abs() < 0.3 && (to - 11.5).abs() < 0.3);
        assert_eq!(line, Some(6));
    }

    #[test]
    fn what_the_train_only_touches_or_passes_is_no_wall() {
        // A floor under it, a bridge over it, and a wall 10 cm beside it.
        let beside = "box min -5 -5 -1 max 30 30 0 texture a\n\
            box min 9 -2 1.5 max 11 2 2 texture a\n\
            box min 5 0.6 0 max 9 1 3 texture a\n";
        assert_eq!(found(&format!("{LINE}{beside}")), []);
        // A post inside the corner, which only the turned train reaches.
        let corner = "box min 18.3 1.4 0 max 18.6 1.7 3 texture a";
        assert_eq!(found(&format!("{LINE}{corner}")).len(), 1);
        // Doors make room.
        let door = "box min 10 -2 0 max 10.5 2 3 texture a entity door\n\
            entity door name door move \"0 0 3\"";
        assert_eq!(found(&format!("{LINE}{door}")), []);
    }

    #[test]
    fn rails_are_no_wall_but_a_platform_along_the_path_can_be() {
        let rails = "sweep line min -0.6 -0.1 max -0.4 0.3 texture a\n";
        assert_eq!(found(&format!("{LINE}{rails}")), []);
        let platform = "sweep line min 0.3 0 max 2 1 texture a\n";
        let hits = found(&format!("{LINE}{platform}"));
        assert!(!hits.is_empty() && hits.iter().all(|hit| hit.2 == Some(6)));
        let beside = "sweep line min 0.6 0 max 2 1 texture a\n";
        assert_eq!(found(&format!("{LINE}{beside}")), []);
    }

    #[test]
    fn a_closed_path_is_tried_all_around() {
        let round = "path round  at 0 0 0 radius 3  at 10 0 0 radius 3  at 10 10 0 radius 3 \
            at 0 10 0 radius 3 closed\n\
            box min 4 -0.5 0.2 max 6 0.5 1.5 texture a entity train\n\
            entity train name train path round axles 1\n";
        assert_eq!(found(round), []);
        let wall = "box min 4 9 0 max 4.5 11 3 texture a";
        assert_eq!(found(&format!("{round}{wall}")).len(), 1);
    }

    #[test]
    fn a_hostile_map_is_not_tried_forever() {
        let mut map = "path long  at -900 0 0  at 900 0 0\n".to_owned();
        for i in 0..200 {
            map += &format!(
                "box min {i} 0 0 max {i}.5 1 1 texture a entity t{i}\n\
                 entity train name t{i} path long\n"
            );
        }
        map += &"box min 0 50 0 max 1 51 1 texture a\n".repeat(4000);
        let start = std::time::Instant::now();
        assert!(tried(&map).is_cut);
        assert!(start.elapsed().as_secs() < 20);
        // Too many hits end it too.
        let walls =
            (0..40).map(|i| format!("box min {} -1 0 max {} 1 3 texture a\n", 4 * i, 4 * i + 1));
        let walls: String = walls.collect();
        let train = "path line at -9 0 0 at 300 0 0\nbox min -8 -0.5 0 max -7 0.5 1 texture a entity t\n\
            entity train name t path line\n";
        let found = tried(&format!("{train}{walls}"));
        assert!(found.is_cut && found.hits.len() == MAX_HITS);
    }
}
