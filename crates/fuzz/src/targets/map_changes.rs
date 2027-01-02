// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Everything that tools and commands do with the lines of a map. What comes out must be
//! a map again.

use super::maps::{SMALL, WORDS, all_brushes, is_extreme, own_brushes};
use crate::Target;
use crate::mutate::Random;
use glam::Vec3;
use map_api::{Map, MapError, Mark};
use shape_tools::alter::{self, Keep, Owner};
use shape_tools::change::{Allowed, Axes, Change, allowed, axes, changed, middle, with_shapes};
use shape_tools::path::{Bend, bent, new_path_name, renamed_path, with_followers};
use shape_tools::ride::{made_on_path, put_on_path};
use shape_tools::with_paths;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use world::{EntityType, EntityTypes, Meaning};

/// Entities with every kind of value that a change has to know, as `types` has them.
const LINKED: &str = "isotope-map 1
spawn at 0 0 0
box min 0 0 0 max 1 0.2 2 texture a entity hall
hull at 3 3 0 at 4 3 0 at 3 4 0 at 4 4 0 at 3.5 3.5 1 texture a on -z b entity hall
cylinder min -3 0 0 max -2 1 2 texture a pitch 90 roll 40
arch min -9 2 0 max -5 4 1 texture a from 20 to 200 thickness 0.2 turn 30 pitch 89.99999
entity door name hall origin \"1 2 3\" move \"0 0 2\"
entity door name \"big hall\" first hall
entity trigger name bell target \"hall lamp-2\" min \"0 0 0\" max \"1 1.5 2\"
path way at 0 9 0 at 9 9 0 radius 2 at 9 18 1
sweep way min -1 0 max -0.9 0.2 texture a
entity stop path way at \"8 9 1\"
entity lamp name lamp-2 way 300 origin \"2 2 2\" exit \"5 0 0\"
light at 0 0 3 radius 4 toward 1 0 0 cone 90
sprite glow at 1 2 3 size 1
mark arrow at 0.5 0 1 facing 0 -1 0 turn 20 entity hall
mark stain at 0 0 0 facing 0.1 0.1 1
force min 5 0 0 max 6 1 1 push 0 0 9 entity hall switch bell
water min 5 5 0 max 6 6 1 texture a switch lamp-2 # wet";

pub const CHANGES: Target = Target {
    name: "map_changes",
    readers: &[
        "shape_tools::alter::copied",
        "shape_tools::alter::cut",
        "shape_tools::alter::renamed",
        "shape_tools::alter::resizing",
        "shape_tools::alter::unswitched",
        "shape_tools::change::allowed",
        "shape_tools::change::changed",
        "shape_tools::change::middle",
        "shape_tools::change::with_shapes",
        "shape_tools::group::Names::new",
        "shape_tools::group::copies_with",
        "shape_tools::group::with_paths",
        "shape_tools::path::new_path_name",
        "shape_tools::path::renamed_path",
        "shape_tools::path::with_followers",
        "shape_tools::group::members",
        "shape_tools::owner::moved_to",
        "shape_tools::ride::made_on_path",
        "shape_tools::ride::put_on_path",
    ],
    shape: WORDS,
    seeds: || vec![SMALL.into(), LINKED.into()],
    max_len: 4096,
    max_memory: 32 << 20,
    max_time: Duration::from_secs(10),
    run: |input| {
        let Ok(map) = map_text::parse(input) else {
            return false;
        };
        let text = std::str::from_utf8(input).unwrap();
        // The same choices for the same input.
        let seed = input.iter().fold(0u64, |sum, byte| {
            sum.wrapping_mul(0x100_0000_01B3) ^ u64::from(*byte)
        });
        let mut random = Random(seed);
        let file = File {
            map: &map,
            text,
            types: &types(),
        };
        let count = text.lines().count();
        for _ in 0..4 {
            // Often one, and sometimes one that has nothing or isn't there.
            let lines: BTreeSet<usize> = (0..=random.below(3))
                .map(|_| random.below(count + 2))
                .collect();
            file.check_changes(&lines, &mut random);
            file.check_copies(&lines, &mut random);
            file.check_rides(&lines, &mut random);
        }
        let line = random.below(count + 2);
        file.check_cut(line, &mut random);
        file.check_names(line);
        file.check_owner(line, &mut random);
        file.check_paths(&mut random);
        true
    },
};

fn types() -> EntityTypes {
    let door = EntityType::new("door", "")
        .property("move", Vec3::X, "")
        .means(Meaning::Way)
        .property("first", None, "")
        .needs_shapes()
        .activatable();
    let lamp = EntityType::new("lamp", "")
        .property("way", 0.0, "")
        .means(Meaning::Facing)
        .property("exit", Vec3::ZERO, "")
        .means(Meaning::Place)
        .activatable();
    let train = EntityType::new("train", "")
        .property("path", "", "")
        .means(Meaning::Path)
        .property("axles", 0.5, "")
        .needs_shapes();
    let stop = EntityType::new("stop", "")
        .property("path", "", "")
        .means(Meaning::Path)
        .property("at", Vec3::ZERO, "")
        .means(Meaning::Place);
    let trigger = EntityType::new("trigger", "").links("target", "");
    let mut types = EntityTypes::default();
    for new in [door, lamp, train, stop, trigger] {
        types.register(new).unwrap();
    }
    types
}

/// Mostly what people write, and sometimes what nobody should.
fn number(random: &mut Random) -> f32 {
    const ODD: [f32; 9] = [
        0.0,
        -0.0,
        1e-9,
        999.9,
        -1000.0,
        1e30,
        f32::MAX,
        f32::INFINITY,
        f32::NAN,
    ];
    match random.below(20) {
        0 => ODD[random.below(ODD.len())],
        n if n < 10 => random.below(17) as f32 / 4.0 - 2.0,
        _ => random.below(1 << 20) as f32 / (1 << 17) as f32 - 4.0,
    }
}

fn vector(random: &mut Random) -> Vec3 {
    Vec3::from([(); 3].map(|()| number(random)))
}

fn on(line: Option<usize>, lines: &BTreeSet<usize>) -> bool {
    line.is_some_and(|line| lines.contains(&line))
}

struct File<'a> {
    map: &'a Map,
    text: &'a str,
    types: &'a EntityTypes,
}

impl File<'_> {
    /// The map with other lines in the place of some, and with new ones at its end.
    fn with(
        &self,
        new: &BTreeMap<usize, Vec<String>>,
        more: &[String],
    ) -> (String, Result<Map, MapError>) {
        let mut lines: Vec<&str> = Vec::new();
        for (i, old) in self.text.lines().enumerate() {
            match new.get(&(i + 1)) {
                Some(new) => lines.extend(new.iter().map(String::as_str)),
                None => lines.push(old),
            }
        }
        lines.extend(more.iter().map(String::as_str));
        assert!(lines.iter().all(|line| !line.contains('\n')));
        let text = lines.join("\n");
        let map = map_text::parse(text.as_bytes());
        (text, map)
    }

    /// Whether rounding could break one of these shapes.
    fn has_extreme(&self, lines: &BTreeSet<usize>) -> bool {
        let shapes = all_brushes(self.map).map(|brush| (brush.line, brush.bounds()));
        let volumes = self.map.volumes.iter().map(|v| (v.line, (v.min, v.max)));
        let mut all = shapes.chain(volumes);
        all.any(|(line, (min, max))| {
            // The wall of an arch as wide as a map is only a line.
            let is_huge = (max - min).max_element() > 50.0;
            on(line, lines) && (is_extreme((min, max)) || is_huge)
        })
    }

    /// Whether an entity with these lines keeps a force that moves with it, but none of its
    /// shapes. The parser refuses that, and says why.
    fn has_force_alone(&self, is_kept: impl Fn(Option<usize>) -> bool) -> bool {
        self.map.volumes.iter().any(|force| {
            let Some(mover) = force.mover.filter(|_| is_kept(force.line)) else {
                return false;
            };
            let shapes = self.map.movers[mover].brushes.iter().map(|b| b.line);
            let mut shapes = shapes.chain(self.map.models_of(mover).map(|m| m.line));
            let entity = &self.map.entities[self.map.movers[mover].entity];
            is_kept(entity.line) && !shapes.any(&is_kept)
        })
    }

    fn check_changes(&self, lines: &BTreeSet<usize>, random: &mut Random) {
        let at = (self.map, self.text);
        let own = [Axes::World, Axes::Own][random.below(2)];
        let can = allowed(lines, at, self.types, own);
        let middle = middle(at, lines);
        assert!(middle.is_none_or(Vec3::is_finite));
        let around = middle.filter(|_| random.below(4) > 0);
        let around = around.unwrap_or_else(|| vector(random));
        let ways = axes(lines, self.text, own);
        assert!(ways.iter().all(|way| (way.length() - 1.0).abs() < 1e-4));

        let axis = random.below(3);
        let mut one = Vec3::ONE;
        one[axis] = number(random).abs();
        let degrees = [90.0, 180.0, -270.0, 360.0, 0.001];
        let degrees = degrees.get(random.below(10)).copied();
        let degrees = degrees.unwrap_or_else(|| f64::from(number(random)) * 100.0);
        let changes = [
            (Change::Move(vector(random)), can.moves),
            (
                Change::Rotate {
                    axis: ways[axis],
                    degrees,
                },
                can.turns[axis],
            ),
            (
                Change::Rotate {
                    axis: vector(random),
                    degrees,
                },
                true,
            ),
            (Change::Scale { by: one, axes: own }, can.scales[axis]),
            (
                Change::Scale {
                    by: Vec3::splat(number(random).abs()),
                    axes: own,
                },
                can.grows,
            ),
        ];
        for (change, can) in changes {
            self.check_change(lines, &change, around, can);
        }

        let keep = [(); 3].map(|()| [Keep::Low, Keep::Middle, Keep::High][random.below(3)]);
        let size = [(); 3].map(|()| (random.below(2) > 0).then_some(number(random).abs()));
        if let Ok((change, around)) = alter::resizing(lines, at, own, keep, |i, _| size[i]) {
            self.check_change(lines, &change, around, can != Allowed::default());
        }
    }

    fn check_change(
        &self,
        lines: &BTreeSet<usize>,
        change: &Change,
        around: Vec3,
        is_allowed: bool,
    ) {
        let at = (self.map, self.text);
        let new = match changed(lines, at, self.types, change, around) {
            Ok(new) => new,
            Err(why) => return assert!(!why.is_empty()),
        };
        let all = with_shapes(self.map, lines);
        // One thing without a shape can only get to another place, which it is itself.
        let is_place = all.len() == 1 && all_brushes(self.map).all(|b| !on(b.line, &all));
        let is_allowed = is_allowed || is_place || new.is_empty();
        assert!(is_allowed, "{lines:?} {change:?} {new:?}");
        assert!(new.keys().all(|line| all.contains(line)));
        let replaced = new.iter().map(|(line, text)| (*line, vec![text.clone()]));
        let (text, after) = self.with(&replaced.collect(), &[]);
        let after = match after {
            Ok(after) => after,
            Err(error) => {
                // The wall of a stretched arch can bend too much, and the curve of a path can
                // become too wide, which only the parser sees.
                let line = error.line.and_then(|line| text.lines().nth(line - 1));
                let kind = line.and_then(map_text::kind);
                let is_bent =
                    matches!(kind, Some("arch" | "path")) && matches!(change, Change::Scale { .. });
                // The same if a path gets too steep for something, or bends too much.
                let follows = kind.and_then(map_text::statement);
                let follows = follows.is_some_and(map_text::Statement::follows_path);
                // Around a place far outside of any map, no digits are left for the shape.
                let is_far = around.abs().max_element() > 1e6;
                let is_extreme =
                    self.has_extreme(&all) || is_squashed(change) || is_bent || follows || is_far;
                assert!(is_extreme, "{change:?} around {around}: {error}\n{new:#?}");
                return;
            }
        };
        assert_eq!(own_brushes(&after).count(), own_brushes(self.map).count());
        assert_eq!(after.entities.len(), self.map.entities.len());
        // And back, so that turning again and again does no harm.
        let back = match *change {
            Change::Move(by) => Change::Move(-by),
            Change::Rotate { axis, degrees } => Change::Rotate {
                axis,
                degrees: -degrees,
            },
            Change::Scale { .. } | Change::Place { .. } => return,
        };
        let Ok(new) = changed(lines, (&after, &text), self.types, &back, around) else {
            return;
        };
        let replaced = new.into_iter().map(|(line, text)| (line, vec![text]));
        let file = File {
            map: &after,
            text: &text,
            types: self.types,
        };
        let Ok(before) = file.with(&replaced.collect(), &[]).1 else {
            return;
        };
        for (old, new) in self.map.marks.iter().zip(&before.marks) {
            let right = |mark: &Mark| Mark::axes(mark.normal.as_dvec3(), mark.turn.into()).0;
            let is_same = new.normal.abs_diff_eq(old.normal, 1e-3)
                && right(new).abs_diff_eq(right(old), 1e-3);
            assert!(is_same, "{change:?} and back: {old:?} {new:?}");
        }
        for (old, new) in own_brushes(self.map).zip(own_brushes(&before)) {
            let ((min, max), (low, high)) = (old.bounds(), new.bounds());
            // Rounding matters most where something turns far away from the middle.
            let far = [min, max, around].map(|p| p.abs().max_element());
            let error = 1e-3 + far.into_iter().fold(0.0, f32::max) * 1e-5;
            let is_same = low.abs_diff_eq(min, error) && high.abs_diff_eq(max, error);
            assert!(
                is_same || is_extreme((min, max)),
                "{change:?} around {around} and back: {old:?} {new:?}"
            );
        }
    }

    fn check_copies(&self, lines: &BTreeSet<usize>, random: &mut Random) {
        let (by, count) = (vector(random), random.below(4));
        let at = (self.map, self.text);
        let Ok(new) = alter::copied(lines, at, by, count, self.types) else {
            return;
        };
        let whole = with_paths(self.map, &with_followers(self.map, lines));
        assert_eq!(new.len(), whole.len() * count);
        let Ok(after) = self.with(&BTreeMap::new(), &new).1 else {
            // Too many of something, or too far away.
            let is_far = by.abs().max_element() > 90.0 || !by.is_finite();
            let error = self.with(&BTreeMap::new(), &new).1.unwrap_err();
            let is_known = is_far
                || self.has_extreme(&whole)
                || self.has_force_alone(|line| on(line, &whole))
                || ["too many", "too long", "1000"]
                    .iter()
                    .any(|why| error.message.contains(why));
            return assert!(is_known, "{by} {count}: {error}\n{new:#?}");
        };
        let (old, new) = after.entities.split_at(self.map.entities.len());
        let name = |entity: &map_api::Entity| {
            let mut all = entity.properties.iter();
            let (_, name) = all.find(|(name, _)| name == "name")?;
            (!name.is_empty()).then(|| name.clone())
        };
        let old: BTreeSet<_> = old.iter().filter_map(name).collect();
        assert!(new.iter().filter_map(name).all(|name| !old.contains(&name)));
    }

    fn check_rides(&self, lines: &BTreeSet<usize>, random: &mut Random) {
        let Some(named) = self.map.paths.get(random.below(4)) else {
            return;
        };
        let (at, name) = ((self.map, self.text), &*named.name);
        let height = (random.below(2) > 0).then(|| number(random));
        let shapes = lines.iter().filter(|line| {
            let mut still = self.map.brushes.iter();
            still.any(|brush| brush.line == Some(**line))
        });
        let text = |line: usize| self.text.lines().nth(line - 1).unwrap();
        let shapes: BTreeMap<_, _> = shapes.map(|line| (*line, text(*line))).collect();
        let put = put_on_path(lines, at, name, height, self.types).map(|new| {
            let new = new.into_iter().map(|(line, text)| (line, vec![text]));
            new.collect()
        });
        let made = made_on_path(&shapes, at, name, self.types).map(|(_, new)| new);
        for result in [put, made] {
            let new = match result {
                Ok(new) => new,
                Err(why) => {
                    assert!(!why.is_empty());
                    continue;
                }
            };
            let (text, after) = self.with(&new, &[]);
            let is_known = match &after {
                Ok(after) => {
                    assert_eq!(own_brushes(after).count(), own_brushes(self.map).count());
                    true
                }
                Err(error) => {
                    let why = ["too many", "too long", "1000"];
                    self.has_extreme(&with_shapes(self.map, lines))
                        || why.iter().any(|why| error.message.contains(why))
                }
            };
            assert!(is_known, "{:?}\n{text}", after.err());
        }
    }

    fn check_paths(&self, random: &mut Random) {
        let all = self.map.paths.iter().filter_map(|path| path.line);
        let Some(line) = all.clone().nth(random.below(all.clone().count().max(1))) else {
            return;
        };
        let text = self.text.lines().nth(line - 1).unwrap();
        let (point, place) = (random.below(6), vector(random).as_dvec3());
        let radius = (random.below(4) > 0).then(|| number(random).into());
        for bend in [
            Bend::Move { point, to: place },
            Bend::Radius { point, radius },
            Bend::Add { point, at: place },
            Bend::Remove { point },
        ] {
            let Ok(new) = bent(text, bend) else {
                continue;
            };
            // What follows the path may not fit any more, and numbers have limits.
            let alone = format!("isotope-map 1\nspawn at 0 0 0\n{new}");
            if let Err(error) = map_text::parse(alone.as_bytes()) {
                assert!(error.message.contains("1000"), "{bend:?}: {error}");
            }
        }

        let name = new_path_name(self.map);
        let new = renamed_path((self.map, self.text), line, &name, self.types).unwrap();
        // And entities that name it.
        let followers = with_followers(self.map, &[line].into());
        assert!(followers.iter().all(|line| new.contains_key(line)));
        let new = new.into_iter().map(|(line, text)| (line, vec![text]));
        let after = self.with(&new.collect(), &[]).1.unwrap();
        assert!(after.paths.iter().any(|path| path.name == name));
        assert_eq!(after.followers.len(), self.map.followers.len());
    }

    fn check_cut(&self, line: usize, random: &mut Random) {
        let at = (self.map, self.text);
        let lines = BTreeSet::from([line]);
        let through = middle(at, &lines).filter(|_| random.below(4) > 0);
        let through = through.unwrap_or_else(|| vector(random));
        let axis = match random.below(2) {
            0 => Vec3::AXES[random.below(3)],
            _ => vector(random),
        };
        let keep = [None, Some(0), Some(1)][random.below(3)];
        let old = self.text.lines().nth(line.wrapping_sub(1));
        let hollowed = old.map(|old| alter::hollowed(old, number(random)));
        for new in [
            Some(alter::cut(at, line, axis, through, keep)),
            hollowed.filter(|_| all_brushes(self.map).any(|b| b.line == Some(line))),
        ] {
            let Some(Ok(new)) = new else {
                continue;
            };
            assert!(!new.is_empty());
            let new = BTreeMap::from([(line, new)]);
            let (text, after) = self.with(&new, &[]);
            let is_known = after.is_ok() || self.has_extreme(&lines);
            assert!(is_known, "{axis} {through}: {:?}\n{text}", after.err());
        }
    }

    fn check_names(&self, line: usize) {
        let at = (self.map, self.text);
        for (line, text) in alter::unswitched(at, &[line].into()) {
            let after = self.with(&BTreeMap::from([(line, vec![text])]), &[]).1;
            let volumes = after.unwrap().volumes;
            let mut volumes = volumes.iter().filter(|v| v.line == Some(line));
            assert!(volumes.all(|volume| volume.switch.is_none()));
        }
        let is_entity = |entity: &&map_api::Entity| entity.line == Some(line);
        for name in ["just-named", "just \"#1\" \\", ""] {
            let Ok(new) = alter::renamed(at, line, name, self.types) else {
                continue;
            };
            let new = new.into_iter().map(|(line, text)| (line, vec![text]));
            let after = match self.with(&new.collect(), &[]).1 {
                Ok(after) => after,
                Err(error) => {
                    let is_known = name.is_empty() || error.message.contains("too many");
                    assert!(is_known || self.text.contains("just"), "{error}");
                    continue;
                }
            };
            if let Some(entity) = after.entities.iter().find(is_entity) {
                let mut names = entity.properties.iter().filter(|(p, _)| p == "name");
                assert!(names.any(|(_, value)| value == name));
            }
            assert_eq!(after.movers.len(), self.map.movers.len());
        }
        for entity in self.map.entities.iter().take(4) {
            let old = self.text.lines().nth(entity.line.unwrap() - 1).unwrap();
            for to in ["just-named", "just #1"] {
                let Ok(new) = alter::linked((entity, old), to, None, self.types) else {
                    continue;
                };
                let new = BTreeMap::from([(entity.line.unwrap(), vec![new])]);
                if let Err(error) = self.with(&new, &[]).1 {
                    let is_limit = ["too many", "too long"];
                    let is_limit = is_limit.iter().any(|why| error.message.contains(why));
                    assert!(is_limit, "{error}");
                }
            }
        }
    }

    fn check_owner(&self, line: usize, random: &mut Random) {
        let is_shape = all_brushes(self.map).any(|brush| brush.line == Some(line));
        let Some(text) = self.text.lines().nth(line.wrapping_sub(1)) else {
            return;
        };
        if !is_shape {
            return;
        }
        let shapes = BTreeMap::from([(line, text)]);
        let door = self.types.get("door").unwrap();
        let to = [Owner::New(door), Owner::World];
        let to = &to[random.below(2)];
        let at = (self.map, self.types);
        let (_, new) = alter::moved_to(at, &shapes, to, None).expect("the line of a shape");
        let after = match self.with(&new, &[]).1 {
            Ok(after) => after,
            Err(error) => {
                let is_known = error.message.contains("too many")
                    || self.has_force_alone(|other| other != Some(line));
                return assert!(is_known, "{error}\n{new:?}");
            }
        };
        assert_eq!(all_brushes(&after).count(), all_brushes(self.map).count());
    }
}

/// Then rounding can break a shape: it gets very flat, or long with thin ends.
fn is_squashed(change: &Change) -> bool {
    let Change::Scale { by, .. } = change else {
        return false;
    };
    by.min_element() < 0.2 || by.max_element() > 5.0
}
