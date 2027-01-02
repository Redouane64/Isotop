// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the shapes of entities can go, without running the game, and where something that
//! follows a path would go through a shape that never moves.

use crate::maps::rounded;
use content::Maps;
use glam::{Quat, Vec3};
use map_api::{Brush, Map};
use paths::{Path, Paths};
use physics_api::{Faces, Follow, Motion, Pose, Way};
use project::Warning;
use script_api::{Call, Languages, MAX_SOURCE_BYTES, Written};
use std::collections::{BTreeMap, BTreeSet};
use world::{EntityId, EntityType, EntityTypes, Meaning, Role, World};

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
/// Of one entity, so that one with many leaves room for the others.
const MAX_HITS: usize = 10;
const MAX_ALL_HITS: usize = 60;
/// Keeps a hostile map from taking forever. In numbers that are compared, so less than a second.
const MAX_WORK: usize = 300_000_000;
/// How far apart the places are at which something is tried to change to another path, in
/// metres.
const SWITCH_STEP: f64 = 0.5;
/// Longer ways are tried at places further apart.
const MAX_SWITCH_STEPS: f64 = 400.0;

/// Where an entity can go, with all that moves along with it.
#[derive(Clone)]
pub struct Ride {
    /// Index into `Map::entities`.
    pub entity: usize,
    /// Indices into `Map::movers`, and how they move.
    moves: Vec<(usize, Motion)>,
    /// The other paths that its properties name, by their numbers.
    named: Vec<u16>,
    /// The other paths that something can lead it on to where they share a track.
    sent: Vec<u16>,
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

/// What the scripts of a project do with paths, as far as their text tells without
/// running them. Nothing is known without a project, or of a script that can't be read.
#[derive(Default)]
pub struct Scripted {
    /// The types whose own scripts lead shapes along a path.
    travel: BTreeSet<String>,
    /// The types whose own scripts set the `path` of an entity.
    switch: BTreeSet<String>,
    /// The paths that scripts lead something on to by their names. With a type if its
    /// script only leads its own entities there.
    sent: BTreeSet<(Option<String>, String)>,
}

impl Scripted {
    pub fn read(maps: &Maps, languages: &Languages, types: &EntityTypes) -> Self {
        let mut scripted = Self::default();
        let scripts = maps
            .project
            .as_ref()
            .map(|project| project.read_scripts(MAX_SOURCE_BYTES).0);
        for (file, source) in scripts.unwrap_or_default() {
            let own = types.iter().filter(|t| t.script() == Some(&*file));
            let own: Vec<&str> = own.map(EntityType::name).collect();
            scripted.add(&own, &languages.calls(&file, &source));
        }
        scripted
    }

    /// The calls of the script that makes the types `own`.
    fn add(&mut self, own: &[&str], calls: &[Call]) {
        let names = || own.iter().map(|name| (*name).to_owned());
        for call in calls {
            let path = match (&*call.function, call.inputs.get(1)) {
                ("follow_path" | "put_on_path", path) => {
                    self.travel.extend(names());
                    path
                }
                ("set", Some(Written::Text(property))) if property == "path" => {
                    self.switch.extend(names());
                    call.inputs.get(2)
                }
                _ => continue,
            };
            let Some(Written::Text(path)) = path else {
                continue;
            };
            match call.inputs.first() {
                Some(Written::Variable(entity)) if entity == "self" => {
                    let sent = names().map(|name| (Some(name), path.clone()));
                    self.sent.extend(sent);
                }
                _ => {
                    self.sent.insert((None, path.clone()));
                }
            }
        }
    }
}

/// Of each entity that can go somewhere. `world` is made of `map`. A type that doesn't say
/// where it goes is only one of them if its script leads shapes along a path.
pub fn rides(world: &World, map: &Map, scripted: &Scripted) -> Vec<Ride> {
    let mover = |id| world.body(id).ok().map(|body| body.mover);
    let ids = world.ids().filter_map(|id| Some((id, mover(id)?)));
    let switches = switches(world, scripted);
    let rides = ids.filter_map(|(id, first)| {
        let entity_type = world.type_of(id).ok()?;
        let tour = match entity_type.can_tour() {
            true => world.tour(id).ok()?,
            false if scripted.travel.contains(entity_type.name()) => {
                along_path(world, id).into_iter().collect()
            }
            false => Vec::new(),
        };
        let moves: Vec<_> = tour
            .into_iter()
            .filter_map(|(id, motion)| Some((mover(id)?, motion)))
            .collect();
        let goes = moves.iter().any(|(_, motion)| motion.leads_away());
        goes.then(|| Ride {
            entity: map.movers[first].entity,
            moves,
            named: named_paths(world, id, false),
            sent: sent_paths(world, id, scripted, &switches),
        })
    });
    rides.collect()
}

/// The whole path that the `path` of an entity names, for a type that doesn't say where it
/// goes, such as one of a script. That leads its shapes with `follow_path`, which takes
/// `axles` and `faces` as these properties say if the type has them, and otherwise turns
/// everywhere around its middle.
fn along_path(world: &World, id: EntityId) -> Option<(EntityId, Motion)> {
    let (number, path) = world.paths().find(world.get(id, "path").ok()?)?;
    let axles = world.get(id, "axles").unwrap_or(0.0).max(0.0);
    let faces = world.get(id, "faces").ok().and_then(Faces::named);
    let home = world.home_on(id, path, axles).ok()?;
    let (from, to) = path.room(axles).unwrap_or((home, home + path.length()));
    let follow = Follow {
        path: number,
        home,
        home_path: number,
        from,
        to,
        start: 0,
        enter: 0.0,
        speed: 1.0,
        gain: 1.0,
        axles: axles as f32,
        faces: faces.unwrap_or(Faces::Everywhere),
    };
    Some((id, follow.into()))
}

/// The paths that an entity names in other properties than `path`, or in that one too.
fn named_paths(world: &World, id: EntityId, with_path: bool) -> Vec<u16> {
    let Ok(entity_type) = world.type_of(id) else {
        return Vec::new();
    };
    let properties = entity_type.properties().iter().filter(|property| {
        let names_path = property.allows.meaning == Some(Meaning::Path);
        names_path && property.role == Role::Setting && (with_path || property.name != "path")
    });
    let names = properties.filter_map(|property| world.get::<&str>(id, &property.name).ok());
    let mut paths: Vec<u16> = names
        .filter_map(|name| Some(world.paths().find(name)?.0))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths
}

/// The entities whose scripts set the `path` of an entity, with the names in their
/// properties and the paths that they name.
fn switches<'a>(world: &'a World, scripted: &Scripted) -> Vec<(Vec<&'a str>, Vec<u16>)> {
    let ids = world
        .ids()
        .filter_map(|id| Some((id, world.type_of(id).ok()?)));
    let ids = ids.filter(|(_, entity_type)| scripted.switch.contains(entity_type.name()));
    let switches = ids.map(|(id, entity_type)| {
        let texts = entity_type.properties().iter();
        let texts = texts.filter_map(|property| world.get::<&str>(id, &property.name).ok());
        let names = texts.flat_map(str::split_whitespace).collect();
        (names, named_paths(world, id, true))
    });
    switches.collect()
}

/// The paths that a script can lead an entity on to: those that a script names itself, and
/// those that an entity of `switches` names together with this one.
fn sent_paths(
    world: &World,
    id: EntityId,
    scripted: &Scripted,
    switches: &[(Vec<&str>, Vec<u16>)],
) -> Vec<u16> {
    let type_name = world.type_of(id).ok().map(EntityType::name);
    let by_name = scripted.sent.iter().filter_map(|(only, path)| {
        let is_meant = only.is_none() || only.as_deref() == type_name;
        is_meant.then_some(world.paths().find(path)?.0)
    });
    let name = world.name(id).ok().filter(|name| !name.is_empty());
    let with_it = switches
        .iter()
        .filter(|(names, _)| name.is_some_and(|name| names.contains(&name)));
    let mut paths: Vec<u16> = by_name
        .chain(with_it.flat_map(|(_, paths)| paths.iter().copied()))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths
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
    /// It is not the path that the entity begins on, but one that it can change to.
    pub is_other: bool,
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
        let path = match self.is_other {
            true => "another path that it can take",
            false => "its path",
        };
        format!(
            "goes through {shape} from {:.1} m to {:.1} m on {path}",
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
                "the {} {}{} {:?}, first near {x} {y} {z}",
                entity.type_name,
                self.summary(),
                if self.is_other { "," } else { "" },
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
            message: "this check has left some out, so trains can go through more \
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
    'ride: for ride in rides {
        let listed = found.hits.len();
        let Some(ways) = ways(ride, &paths, &mut work) else {
            found.is_cut = true;
            return found;
        };
        // The rails of every path that it can be on.
        let own: Vec<u16> = ways.iter().filter_map(|moves| first(moves)).collect();
        let own: Vec<_> = own.iter().filter_map(|n| paths.get(*n)).collect();
        let moves = ways.iter().enumerate();
        for (other, &(mover, motion)) in
            moves.flat_map(|(i, moves)| moves.iter().map(move |m| (i, m)))
        {
            let Way::Follow(follow) = motion.way() else {
                continue;
            };
            let (Some(path), Some(home_path)) =
                (paths.get(follow.path), paths.get(follow.home_path))
            else {
                continue;
            };
            let train: Vec<_> = map.solids_of(mover).map(Solid::of).collect();
            let (home, _) = follow.touch(follow.home, home_path);
            let lowest = train.iter().map(|solid| solid.min.z);
            let rails = lowest.fold(f32::MAX, f32::min) - home.z + RAILS;
            let is_rail = |(line, solid): &&(Option<usize>, Solid)| {
                let laid = line.and_then(|line| map.followed_by(line));
                let laid = laid.filter(|laid| own.iter().any(|path| laid.path == **path));
                laid.is_some_and(|laid| solid.height_above(&laid.path) <= rails)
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
                        if found.hits.len() == MAX_ALL_HITS {
                            found.is_cut = true;
                            return found;
                        }
                        if found.hits.len() - listed == MAX_HITS {
                            found.is_cut = true;
                            continue 'ride;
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
                            is_other: other > 0,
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

/// The number of the path that the first of these follows.
fn first(moves: &[(usize, Motion)]) -> Option<u16> {
    match moves.first()?.1.way() {
        Way::Follow(follow) => Some(follow.path),
        _ => None,
    }
}

/// How everything of a ride moves on each path that it can be on: first as the map has it,
/// and then on every other path that its properties name, or that something can lead it on
/// to and that is the same as one of the others where all of it has room, so that it can
/// change there. `None` if that took too much `work`.
fn ways(ride: &Ride, paths: &Paths, work: &mut usize) -> Option<Vec<Vec<(usize, Motion)>>> {
    let mut ways = vec![ride.moves.clone()];
    let follows = |moves: &[(usize, Motion)]| -> Option<Vec<(usize, Follow)>> {
        let follows = moves.iter().map(|(mover, motion)| match motion.way() {
            Way::Follow(follow) => Some((*mover, follow)),
            _ => None,
        });
        follows.collect()
    };
    // Only what goes along one path all together can change to another one.
    if !follows(&ride.moves)
        .is_some_and(|all| all.iter().all(|f| Some(f.1.path) == first(&ride.moves)))
    {
        return Some(ways);
    }
    let mut next = 0;
    while let Some(moves) = ways.get(next).and_then(|moves| follows(moves)) {
        next += 1;
        let lead = moves[0].1;
        let Some(here) = paths.get(lead.path) else {
            continue;
        };
        // How far it reaches behind and ahead of the first one.
        let ends = moves.iter().map(|(_, follow)| {
            let (behind, half) = (lead.from - follow.from, f64::from(follow.axles) / 2.0);
            (-behind - half, -behind + half)
        });
        let (back, front) = ends.fold((0.0, 0.0), |(a, b): (f64, f64), (c, d)| {
            (a.min(c), b.max(d))
        });
        let mut number = 0;
        while let Some(other) = paths.get(number) {
            let is_tried = ways.iter().any(|moves| first(moves) == Some(number));
            let mut joins = !is_tried && ride.named.contains(&number);
            let steps = match !is_tried && !joins && ride.sent.contains(&number) {
                false => 0,
                true => ((lead.to - lead.from).abs() / SWITCH_STEP).clamp(1.0, MAX_SWITCH_STEPS)
                    as usize,
            };
            for step in 0..steps {
                *work = work.checked_sub(100 * (here.parts().len() + other.parts().len()))?;
                let at = lead.from + (lead.to - lead.from) * (step as f64 + 0.5) / steps as f64;
                if here.shared(other, at, (at + back, at + front)).is_some() {
                    joins = true;
                    break;
                }
            }
            if joins {
                ways.push(on_path(&moves, number, other));
            }
            number += 1;
        }
    }
    Some(ways)
}

/// The same ride along the whole of another path.
fn on_path(moves: &[(usize, Follow)], number: u16, path: &Path) -> Vec<(usize, Motion)> {
    let lead = moves[0].1;
    let behind = |follow: &Follow| lead.from - follow.from;
    let (mut from, mut to) = (0.0_f64, path.length());
    for (_, follow) in moves {
        if let Some((first, last)) = path.room(follow.axles.into()) {
            from = from.max(first + behind(follow));
            to = to.min(last + behind(follow));
        }
    }
    let moves = moves.iter().map(|(mover, follow)| {
        let follow = Follow {
            path: number,
            from: from - behind(follow),
            to: to.max(from) - behind(follow),
            ..*follow
        };
        (*mover, follow.into())
    });
    moves.collect()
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

    /// What a script tells that makes the types `own` and has these calls.
    fn script(own: &[&str], calls: &[(&str, &[Written])]) -> Scripted {
        let calls = calls.iter().map(|(function, inputs)| Call {
            function: (*function).into(),
            line: 1,
            inputs: inputs.to_vec(),
        });
        let mut scripted = Scripted::default();
        scripted.add(own, &calls.collect::<Vec<_>>());
        scripted
    }

    fn text(text: &str) -> Written {
        Written::Text(text.into())
    }

    fn variable(name: &str) -> Written {
        Written::Variable(name.into())
    }

    /// A script of another type that leads something on to the path `side`.
    fn to_side() -> Scripted {
        let inputs = [variable("train"), text("path"), text("side")];
        script(&["points"], &[("set", &inputs)])
    }

    fn tried_by(scripted: &Scripted, more: Option<EntityType>, lines: &str) -> (Found, Map) {
        let map = format!("isotope-map 1\nspawn at 0 0 9\n{lines}");
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        let mut types: EntityTypes = registry.take().unwrap();
        if let Some(more) = more {
            types.register(more).unwrap();
        }
        let mut world = World::new(types, TICK);
        assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
        (hits(&map, &rides(&world, &map, scripted)), map)
    }

    fn tried(lines: &str) -> Found {
        tried_by(&Scripted::default(), None, lines).0
    }

    fn found(lines: &str) -> Vec<(f64, f64, Option<usize>)> {
        found_by(&Scripted::default(), lines)
    }

    fn found_by(scripted: &Scripted, lines: &str) -> Vec<(f64, f64, Option<usize>)> {
        let found = tried_by(scripted, None, lines).0;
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

    fn messages(scripted: &Scripted, cart: EntityType, lines: &str) -> Vec<String> {
        let (found, map) = tried_by(scripted, Some(cart), lines);
        assert!(!found.is_cut);
        let warnings = found.warnings("a.map", &map);
        warnings.into_iter().map(|w| w.message).collect()
    }

    /// The messages if the script of the cart leads it along a path that is not known.
    fn tried_with(cart: EntityType, lines: &str) -> Vec<String> {
        let follows = script(
            &["cart"],
            &[("follow_path", &[variable("self"), Written::Other])],
        );
        messages(&follows, cart, lines)
    }

    /// A type as a script makes it: shapes and a `path`, and nothing that says where it goes.
    fn cart() -> EntityType {
        EntityType::new("cart", "")
            .property("path", "", "")
            .means(Meaning::Path)
            .needs_shapes()
    }

    #[test]
    fn a_type_with_a_path_is_only_tried_if_its_script_leads_along_paths() {
        let cart_on_line = LINE.replace("entity train name train path line axles 1", "");
        let wall = "box min 10 -2 0 max 10.5 2 3 texture a";
        let lines = format!("{cart_on_line}entity cart name train path line\n{wall}");
        assert_eq!(tried_with(cart(), &lines).len(), 1);
        let puts = script(&["cart"], &[("put_on_path", &[])]);
        assert_eq!(messages(&puts, cart(), &lines).len(), 1);
        // Its `path` can be one that it stands across. Nothing is known without scripts,
        // and the scripts of other types and other functions tell nothing.
        assert_eq!(messages(&Scripted::default(), cart(), &lines), [""; 0]);
        let other = script(
            &["lift"],
            &[("follow_path", &[variable("self"), text("line")])],
        );
        assert_eq!(messages(&other, cart(), &lines), [""; 0]);
        let reads = [variable("self"), text("path")];
        let sets = [variable("self"), text("path"), text("line")];
        let stands = script(&["cart"], &[("get", &reads), ("set", &sets)]);
        assert_eq!(messages(&stands, cart(), &lines), [""; 0]);
    }

    #[test]
    fn the_hits_of_one_ride_leave_room_for_the_next() {
        // The first wagon meets 15 walls, and the second one behind them a single one.
        let walls =
            (0..15).map(|i| format!("box min {} -1 0 max {} 1 3 texture a\n", 4 * i, 4 * i + 1));
        let walls: String = walls.collect();
        let lines = format!(
            "path line at -9 0 0 at 300 0 0\npath far at -9 50 0 at 300 50 0\n\
             box min -8 -0.5 0 max -7 0.5 1 texture a entity a\n\
             box min -8 49.5 0 max -7 50.5 1 texture a entity b\n\
             entity train name a path line\nentity train name b path far\n\
             box min 100 49 0 max 101 51 3 texture a\n{walls}"
        );
        let found = tried(&lines);
        assert!(found.is_cut);
        let of = |entity| found.hits.iter().filter(|hit| hit.entity == entity).count();
        assert_eq!((of(0), of(1)), (MAX_HITS, 1));
    }

    #[test]
    fn any_type_with_shapes_and_a_path_is_tried() {
        let cart_on_line = LINE.replace("entity train name train path line axles 1", "");
        let cart_on_line = format!("{cart_on_line}entity cart name train path line\n");
        assert_eq!(tried_with(cart(), &cart_on_line), [""; 0]);
        let wall = "box min 10 -2 0 max 10.5 2 3 texture a";
        let [hit] = &tried_with(cart(), &format!("{cart_on_line}{wall}"))[..] else {
            panic!();
        };
        let expected = "the cart goes through the shape on line 7 from ";
        assert!(hit.starts_with(expected), "{hit}");
        assert!(hit.contains(" on its path \"line\", first near "), "{hit}");
        // Not one without a path, or with a path that something else is meant to follow.
        let free = cart_on_line.replace("path line\n", "\n");
        assert_eq!(tried_with(cart(), &format!("{free}{wall}")), [""; 0]);
        let other = EntityType::new("cart", "")
            .property("route", "", "")
            .means(Meaning::Path)
            .needs_shapes();
        let route = cart_on_line.replace("path line\n", "route line\n");
        assert_eq!(tried_with(other, &format!("{route}{wall}")), [""; 0]);
    }

    /// Two tracks that are the same for 12 m, and a wagon of 2 m that begins on `main`.
    const POINTS: &str = "path main  at 0 0 0  at 40 0 0\n\
        path side  at 0 0 0  at 12 0 0 radius 4  at 30 18 0\n\
        box min 1 -0.5 0.2 max 3 0.5 1.5 texture a entity train\n\
        entity train name train path main axles 1\n";

    #[test]
    fn a_path_that_shares_a_track_is_tried_too() {
        assert_eq!(found_by(&to_side(), POINTS), []);
        // On the track that only the other path has.
        let wall = "box min 24 10 0 max 25 14 3 texture a";
        let (found, map) = tried_by(&to_side(), None, &format!("{POINTS}{wall}"));
        let [hit] = &found.hits[..] else {
            panic!("{found:?}");
        };
        assert!(hit.is_other && hit.path == 1 && hit.line == Some(7));
        let message = &found.warnings("a.map", &map)[0].message;
        let expected = "the train goes through the shape on line 7 from ";
        assert!(message.starts_with(expected), "{message}");
        assert!(
            message.contains(" on another path that it can take, \"side\", first near "),
            "{message}"
        );
    }

    /// A lever as a script makes it, which can set the `path` of what it names.
    fn lever() -> EntityType {
        let lever = EntityType::new("points", "").property("train", "", "");
        lever.property("branch", "", "").means(Meaning::Path)
    }

    fn sets_path(own: &[&str], entity: &str, path: Written) -> Scripted {
        script(own, &[("set", &[variable(entity), text("path"), path])])
    }

    #[test]
    fn a_path_that_shares_a_track_is_only_tried_if_something_leads_there() {
        let wall = "box min 24 10 0 max 25 14 3 texture a\n";
        let lines = format!("{POINTS}{wall}");
        let is_tried = |scripted: &Scripted, lines: &str| {
            let (found, _) = tried_by(scripted, Some(lever()), lines);
            assert!(!found.is_cut && found.hits.iter().all(|hit| hit.is_other));
            !found.hits.is_empty()
        };
        // Nothing switches the points, or only to another path, or only something else.
        assert!(!is_tried(&Scripted::default(), &lines));
        assert!(!is_tried(
            &sets_path(&["points"], "train", text("main")),
            &lines
        ));
        assert!(!is_tried(
            &sets_path(&["points"], "self", text("side")),
            &lines
        ));
        assert!(!is_tried(
            &sets_path(&["points"], "train", Written::Other),
            &lines
        ));
        // A script names the path, for any entity or for those of its own type.
        assert!(is_tried(&to_side(), &lines));
        assert!(is_tried(
            &sets_path(&["train"], "self", text("side")),
            &lines
        ));
        let follows = [variable("self"), text("side"), Written::Other];
        assert!(is_tried(
            &script(&["train"], &[("follow_path", &follows)]),
            &lines
        ));
        // An entity whose script sets a path names the train and the path.
        let sets = sets_path(&["points"], "train", Written::Other);
        let with = |lever: &str| format!("{lines}entity points {lever}\n");
        assert!(is_tried(&sets, &with("train train branch side")));
        assert!(!is_tried(&sets, &with("train other branch side")));
        assert!(!is_tried(&sets, &with("train train branch main")));
        assert!(!is_tried(
            &Scripted::default(),
            &with("train train branch side")
        ));
    }

    #[test]
    fn a_path_that_only_crosses_or_is_too_short_to_change_is_not_tried() {
        let found = |lines: &str| found_by(&to_side(), lines);
        let wall = "box min 24 10 0 max 25 14 3 texture a";
        // It crosses the first one, and then it touches it the other way round.
        let crossing = POINTS.replace(
            "path side  at 0 0 0  at 12 0 0",
            "path side  at 6 -9 0  at 12 0 0",
        );
        assert_eq!(found(&format!("{crossing}{wall}")), []);
        let back = POINTS.replace(
            "path side  at 0 0 0  at 12 0 0 radius 4  at 30 18 0",
            "path side  at 30 18 0  at 12 0 0 radius 4  at 0 0 0",
        );
        assert_ne!(back, POINTS);
        assert_eq!(found(&format!("{back}{wall}")), []);
        // The same for less than the wagon is long between its axles.
        let short = POINTS.replace("axles 1", "axles 12");
        assert_eq!(found(&format!("{short}{wall}")), []);
        // The path of another train beside it, which shares nothing.
        let apart = POINTS.replace(
            "path side  at 0 0 0  at 12 0 0",
            "path side  at 0 3 0  at 12 3 0",
        );
        assert_eq!(found(&format!("{apart}{wall}")), []);
    }

    #[test]
    fn the_rails_of_both_tracks_are_no_wall() {
        let rails = "sweep main min -0.6 -0.1 max -0.4 0.3 texture a\n\
            sweep side min -0.6 -0.1 max -0.4 0.3 texture a\n";
        assert_eq!(found_by(&to_side(), &format!("{POINTS}{rails}")), []);
    }

    #[test]
    fn a_path_that_another_property_names_is_tried_too() {
        let cart = cart().property("siding", "", "").means(Meaning::Path);
        let wall = "box min 24 10 0 max 25 14 3 texture a";
        // They meet only at a point, so nothing but the property tells.
        let lines = "path main  at 0 0 0  at 40 0 0\n\
            path side  at 0 0 0  at 30 18 0\n\
            box min 1 -0.5 0.2 max 3 0.5 1.5 texture a entity train\n";
        let plain = format!("{lines}entity cart name train path main\n{wall}");
        assert_eq!(tried_with(cart.clone(), &plain), [""; 0]);
        let named = format!("{lines}entity cart name train path main siding side\n{wall}");
        let [hit] = &tried_with(cart, &named)[..] else {
            panic!();
        };
        assert!(
            hit.contains("another path that it can take, \"side\""),
            "{hit}"
        );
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
        let mut map = "path line at -9 0 0 at 300 0 0\n".to_owned();
        for i in 0..10 {
            map += &format!(
                "box min -8 -0.5 0.{i} max -7 0.5 0.{i}5 texture a entity t{i}\n\
                 entity train name t{i} path line\n"
            );
        }
        let walls =
            (0..40).map(|i| format!("box min {} -1 0 max {} 1 30 texture a\n", 4 * i, 4 * i + 1));
        let found = tried(&format!("{map}{}", walls.collect::<String>()));
        assert!(found.is_cut && found.hits.len() == MAX_ALL_HITS);
    }
}
