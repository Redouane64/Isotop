// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the program knows about the entities of a map: their types, which of them
//! refer to which, and what is wrong with them.

use crate::play::TICK;
use crate::rides::{Found, Ride, Scripted, rides};
use crate::still_lights::{StillLight, still_lights};
use crate::things::bounds_of_lights;
use editor_api::{Line, place};
use glam::Vec3;
use map_api::{Entity, Map};
use paths::{Paths, Spot};
use shape_tools::ride::path_property;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use ui_egui::egui::Color32;
use world::{EntityTypes, Meaning, World, parse_vector};

/// Keeps a hostile map, where everything refers to everything, from holding up the
/// window.
const MAX_LINKS: usize = 4096;
/// Of the mark that shows where a train stops, in metres.
const STOP: f32 = 1.5;

#[derive(Default)]
pub struct Known {
    pub types: Arc<EntityTypes>,
    links: BTreeSet<(usize, usize)>,
    /// What names a path.
    riders: Vec<Rider>,
    rides: Vec<Ride>,
    paths: Paths,
    /// Those that entities give before anything happens.
    pub lights: Vec<StillLight>,
    /// Where trains go through shapes. It takes a moment, so it comes after the rest.
    pub found: Found,
    /// The entity, and what is wrong with it. The first ones, as `compile-map` says
    /// them.
    pub problems: Vec<(usize, String)>,
    /// How many there are.
    pub problem_count: usize,
}

/// An entity that names a path, such as a train or a stop.
struct Rider {
    entity: usize,
    /// Index into `Map::paths`.
    path: usize,
    /// Its place on the path.
    spot: Spot,
    /// It has only a place, such as a stop.
    is_stop: bool,
}

/// Whose links to show.
#[derive(Clone, Copy)]
pub enum Of {
    All,
    /// Index into `Map::entities`.
    Entity(usize),
    /// Index into `Map::paths`.
    Path(usize),
}

impl Known {
    pub fn new(types: EntityTypes, map: &Map, scripted: &Scripted) -> Self {
        let mut world = World::new(types, TICK);
        let warnings = game_server::create_entities(&mut world, map);
        let problems = warnings.first.into_iter();
        Self {
            types: world.shared_types(),
            links: links(world.types(), &map.entities),
            riders: riders(world.types(), map),
            rides: rides(&world, map, scripted),
            paths: world.paths().clone(),
            lights: still_lights(&world),
            found: Found::default(),
            problems: problems.map(|w| (w.entity, w.error.to_string())).collect(),
            problem_count: warnings.total,
        }
    }

    /// From an entity to each one that it names, as indices into `Map::entities`.
    pub fn links(&self) -> &BTreeSet<(usize, usize)> {
        &self.links
    }

    /// The same map after a small change. What is wrong with the new version is found
    /// later, on another thread.
    pub fn follow(&mut self, old: &Map, new: &Map) {
        self.links = links(&self.types, &new.entities);
        self.riders = riders(&self.types, new);
        self.found = Found::default();
        if old.movers.len() != new.movers.len() {
            self.rides.clear();
            self.lights.retain(|light| !light.moves());
        }
        if old.entities.len() != new.entities.len() {
            self.rides.clear();
            self.problems.clear();
            self.problem_count = 0;
        }
    }

    pub fn rides(&self) -> &[Ride] {
        &self.rides
    }

    /// Where the shapes of an entity can go, and the paths for that.
    pub fn ride(&self, entity: usize) -> Option<(&Ride, &Paths)> {
        let ride = self.rides.iter().find(|ride| ride.entity == entity)?;
        Some((ride, &self.paths))
    }

    /// The links between entities that have a place, as arrows, and from trains and stops to
    /// their paths.
    pub fn arrows(&self, map: &Map, of: Of, color: Color32) -> Vec<Line> {
        let shapes = map.movers.iter().enumerate();
        let shapes = shapes.filter_map(|(i, mover)| Some((mover.entity, map.mover_bounds(i)?)));
        let shapes: HashMap<_, _> = shapes.collect();
        let middle = |i: usize| {
            let bounds = shapes.get(&i).copied();
            let bounds = bounds.or_else(|| bounds_of_lights(map, i));
            let bounds = bounds.or_else(|| place(&map.entities[i]));
            bounds.map(|(min, max)| (min + max) / 2.0)
        };
        let links = self.links.iter().filter(|(a, b)| match of {
            Of::All => true,
            Of::Entity(of) => of == *a || of == *b,
            Of::Path(_) => false,
        });
        let ends = links.filter_map(|&(a, b)| Some((middle(a)?, middle(b)?)));
        let riders = self.riders.iter().filter(|rider| match of {
            Of::All => true,
            Of::Entity(of) => of == rider.entity,
            Of::Path(of) => of == rider.path,
        });
        let riders = riders.filter_map(|rider| Some((middle(rider.entity)?, rider.spot.place)));
        ends.chain(riders)
            .flat_map(|(a, b)| arrow(a, b))
            .map(|ends| Line { ends, color })
            .collect()
    }

    /// Lines across the paths where trains stop.
    pub fn stops(&self, color: Color32) -> impl Iterator<Item = Line> {
        let stops = self.riders.iter().filter(|rider| rider.is_stop);
        stops.map(move |stop| {
            let Spot { place, direction } = stop.spot;
            let side = direction.cross(Vec3::Z).normalize_or(Vec3::X) * (STOP / 2.0);
            let ends = [place - side, place + side];
            Line { ends, color }
        })
    }
}

fn riders(types: &EntityTypes, map: &Map) -> Vec<Rider> {
    let paths: HashMap<_, _> = (map.paths.iter().enumerate())
        .map(|(i, named)| (&*named.name, i))
        .collect();
    let riders = map.entities.iter().enumerate().filter_map(|(i, entity)| {
        let known = types.get(&entity.type_name)?;
        let value = |property: &str| {
            let mut values = entity.properties.iter();
            values.find_map(|(name, value)| (name == property).then_some(&**value))
        };
        let path = *paths.get(value(&path_property(known)?.name)?)?;
        let mut all = known.properties().iter();
        let at = all.find(|property| property.allows.meaning == Some(Meaning::Place));
        let at = at.and_then(|at| parse_vector(value(&at.name)?));
        let bounds = || {
            let mover = map.movers.iter().position(|mover| mover.entity == i)?;
            map.mover_bounds(mover)
        };
        let on = match at {
            Some(at) => at,
            None => {
                let (min, max) = bounds()?;
                ((min + max) / 2.0).with_z(min.z)
            }
        };
        let of = &map.paths[path].path;
        Some(Rider {
            entity: i,
            path,
            spot: of.at(of.nearest(on)),
            is_stop: at.is_some(),
        })
    });
    riders.take(MAX_LINKS).collect()
}

/// The lines of an arrow whose head can be seen from every side.
fn arrow(from: Vec3, to: Vec3) -> Vec<[Vec3; 2]> {
    let Some(forward) = (to - from).try_normalize() else {
        return Vec::new();
    };
    let size = (from.distance(to) / 4.0).min(0.3);
    let (a, b) = forward.any_orthonormal_pair();
    let head = [a, -a, b, -b].map(|side| [to, to + (side * 0.5 - forward) * size]);
    [vec![[from, to]], head.to_vec()].concat()
}

fn links(types: &EntityTypes, entities: &[Entity]) -> BTreeSet<(usize, usize)> {
    let links = crate::links::links(types, entities, MAX_LINKS).into_iter();
    links.map(|(from, to, _)| (from, to)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(lines: &str) -> (Known, Map) {
        let map = format!("isotope-map 1\nspawn at 0 0 0\n{lines}");
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        (
            Known::new(registry.take().unwrap(), &map, &Scripted::default()),
            map,
        )
    }

    #[test]
    fn links_lead_to_everything_with_the_name() {
        let (known, map) = known(
            "entity trigger  target \"both both nobody\"  min \"0 0 0\"  max \"2 2 2\"\n\
             entity relay  name both\n\
             entity door  name both\n\
             box min 4 0 0 max 6 2 2 texture a entity both-2\n\
             entity door  name both-2\n\
             entity stop  name here  next there  target both-2\n\
             entity stop  name there  next here  move \"1 2 3\"\n\
             entity nonsense  target both",
        );
        let links: Vec<_> = known.links.iter().copied().collect();
        assert_eq!(links, [(0, 1), (0, 2), (4, 3), (4, 5), (5, 4)]);
        // Only the last door has a place, and nothing with a place leads there.
        assert!(known.arrows(&map, Of::All, Color32::WHITE).is_empty());
        let problems: Vec<_> = known.problems.iter().map(|(i, _)| *i).collect();
        assert!(
            problems.contains(&0) && problems.contains(&6),
            "{problems:?}"
        );
    }

    #[test]
    fn an_arrow_goes_from_the_middle_to_the_middle() {
        let (known, map) = known(
            "entity trigger  target hall  min \"0 0 0\"  max \"2 2 2\"\n\
             entity door  name hall\n\
             box min 4 0 0 max 6 2 2 texture a entity hall\n\
             entity trigger  target hall  min \"0 4 0\"  max \"2 6 2\"",
        );
        assert_eq!(known.problems, []);
        let lines = |of| known.arrows(&map, of, Color32::WHITE);
        let to = Vec3::new(5.0, 1.0, 1.0);
        let one = lines(Of::Entity(0));
        assert_eq!(one[0].ends, [Vec3::ONE, to]);
        // The rest is the head, close to the end.
        assert!(one.len() > 1);
        assert!(
            one[1..]
                .iter()
                .flat_map(|l| l.ends)
                .all(|p| p.distance(to) < 0.5)
        );
        assert_eq!(lines(Of::Entity(1)).len(), 2 * one.len());
        assert_eq!(lines(Of::All).len(), 2 * one.len());
    }

    #[test]
    fn trains_and_stops_are_linked_to_their_path_and_stops_marked_on_it() {
        let (known, map) = known(
            "path line  at 0 0 0  at 10 0 0\n\
             box min 2 2 0 max 4 4 2 texture a entity train\n\
             entity train  name train  path line\n\
             entity stop  path line  at \"7 3 0\"\n\
             entity stop  path line  at \"9 0 0\"",
        );
        let lines = |of| known.arrows(&map, of, Color32::WHITE);
        let train = lines(Of::Entity(0));
        let ends = [Vec3::new(3.0, 3.0, 1.0), Vec3::new(3.0, 0.0, 0.0)];
        assert_eq!(train[0].ends, ends);
        // The last stop is on the path.
        assert_eq!(lines(Of::Path(0)).len(), 2 * train.len());
        assert!(lines(Of::Path(1)).is_empty());
        let stops: Vec<_> = known.stops(Color32::WHITE).map(|line| line.ends).collect();
        let across = |x: f32| [Vec3::new(x, 0.75, 0.0), Vec3::new(x, -0.75, 0.0)];
        assert_eq!(stops, [across(7.0), across(9.0)]);
    }

    #[test]
    fn a_map_where_everything_is_linked_has_an_end() {
        let all = "entity relay  name a  target a\n".repeat(8192);
        let (known, _) = known(&all);
        assert_eq!(known.links.len(), MAX_LINKS);
    }
}
