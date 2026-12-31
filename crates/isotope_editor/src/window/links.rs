// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the program knows about the entities of a map: their types, which of them
//! refer to which, and what is wrong with them.

use crate::play::TICK;
use editor_api::{Line, place};
use glam::Vec3;
use map_api::{Entity, Map};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use ui_egui::egui::Color32;
use world::{EntityType, EntityTypes, MAX_LINKED, Role, Value, World};

/// Keeps a hostile map, where everything refers to everything, from holding up the
/// window.
const MAX_LINKS: usize = 4096;

#[derive(Default)]
pub struct Known {
    pub types: Arc<EntityTypes>,
    links: BTreeSet<(usize, usize)>,
    /// The entity, and what is wrong with it. The first ones, as `compile-map` says
    /// them.
    pub problems: Vec<(usize, String)>,
    /// How many there are.
    pub problem_count: usize,
}

impl Known {
    pub fn new(types: EntityTypes, map: &Map) -> Self {
        let mut world = World::new(types, TICK);
        let warnings = game_server::create_entities(&mut world, map);
        let problems = warnings.first.into_iter();
        Self {
            types: world.shared_types(),
            links: links(world.types(), &map.entities),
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
        if old.entities.len() != new.entities.len() {
            self.problems.clear();
            self.problem_count = 0;
        }
    }

    /// The links between entities that have a place, as arrows, for one entity or
    /// for all.
    pub fn arrows(&self, map: &Map, of: Option<usize>, color: Color32) -> Vec<Line> {
        let shapes = map
            .movers
            .iter()
            .map(|mover| (mover.entity, mover.bounds()));
        let shapes: HashMap<_, _> = shapes.collect();
        let middle = |i: usize| {
            let bounds = shapes.get(&i).copied().or_else(|| place(&map.entities[i]));
            bounds.map(|(min, max)| (min + max) / 2.0)
        };
        let links = self.links.iter();
        let links = links.filter(|(a, b)| of.is_none_or(|of| of == *a || of == *b));
        let ends = links.filter_map(|&(a, b)| Some((middle(a)?, middle(b)?)));
        ends.flat_map(|(a, b)| arrow(a, b))
            .map(|ends| Line { ends, color })
            .collect()
    }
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
    let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, entity) in entities.iter().enumerate() {
        let names = entity.properties.iter().filter(|(name, _)| name == "name");
        for (_, name) in names.filter(|_| types.get(&entity.type_name).is_some()) {
            named.entry(name).or_default().push(i);
        }
    }
    let of_name = |name: &str| named.get(name).map_or(&[][..], Vec::as_slice);
    let mut links = BTreeSet::new();
    for (i, entity) in entities.iter().enumerate() {
        let Some(entity_type) = types.get(&entity.type_name) else {
            continue;
        };
        for (property, text) in &entity.properties {
            let mut found = Vec::new();
            match kind(entity_type, property) {
                Some(Kind::Links) => {
                    let names = text.split_whitespace().take(MAX_LINKED);
                    found.extend(names.flat_map(of_name).take(MAX_LINKED));
                }
                Some(Kind::Entity) => found.extend(of_name(text).first()),
                None => {}
            }
            for &to in found {
                if links.len() == MAX_LINKS {
                    return links;
                }
                links.insert((i, to));
            }
        }
    }
    links
}

enum Kind {
    /// The names of any number of entities.
    Links,
    /// The name of one.
    Entity,
}

fn kind(entity_type: &EntityType, name: &str) -> Option<Kind> {
    let mut properties = entity_type.properties().iter();
    let property = properties.find(|property| property.name == name)?;
    match (property.role, &property.default) {
        (Role::Links, _) => Some(Kind::Links),
        (Role::Setting, Value::Entity(_)) => Some(Kind::Entity),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(lines: &str) -> (Known, Map) {
        let map = format!("isotope-map 1\nspawn at 0 0 0\n{lines}");
        let map = map_text::parse(map.as_bytes()).unwrap();
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        (Known::new(registry.take().unwrap(), &map), map)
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
        assert!(known.arrows(&map, None, Color32::WHITE).is_empty());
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
        let one = lines(Some(0));
        assert_eq!(one[0].ends, [Vec3::ONE, to]);
        // The rest is the head, close to the end.
        assert!(one.len() > 1);
        assert!(
            one[1..]
                .iter()
                .flat_map(|l| l.ends)
                .all(|p| p.distance(to) < 0.5)
        );
        assert_eq!(lines(Some(1)).len(), 2 * one.len());
        assert_eq!(lines(None).len(), 2 * one.len());
    }

    #[test]
    fn a_map_where_everything_is_linked_has_an_end() {
        let all = "entity relay  name a  target a\n".repeat(8192);
        let (known, _) = known(&all);
        assert_eq!(known.links.len(), MAX_LINKS);
    }
}
