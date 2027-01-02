// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the panel Entities lists: its rows in their order, by type or as a tree of what
//! starts what. This runs once for each version of the map, search or opened row, and not
//! for every frame.

use super::light::{WORLD, find_world};
use super::links::Known;
use super::marks::{color, color_of_light, missing};
use super::path_rows::meters;
use editor_api::{Icon, Kind, icon_of, makes_sound, place};
use map_api::{Entity, Map, Mover};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use ui_egui::egui::Color32;

/// What a row stands for, by its place in the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Entity(usize),
    /// A line of the map with a shape of an entity.
    Shape {
        entity: usize,
        line: usize,
    },
    Light(usize),
    Spawn(usize),
    /// One that belongs to no entity.
    Model(usize),
    Path(usize),
    /// The statement of the sun, the sky or the ambient light.
    World(&'static str),
}

pub struct Row {
    /// The same in the next version of the map, as far as that can be told.
    pub key: u64,
    /// In how many others it is.
    pub depth: usize,
    /// None if nothing is inside.
    pub is_open: Option<bool>,
    /// None for the title of a section.
    pub item: Option<Item>,
    pub icon: Option<Icon>,
    pub color: Color32,
    pub name: String,
    /// Whether that is no real name.
    pub is_faint: bool,
    /// At the right.
    pub note: String,
    /// The name together with what it is, for searching and for screen readers.
    pub label: String,
    pub problem: Option<String>,
    pub hint: &'static str,
}

/// Where the rows come from.
pub struct Source<'a> {
    pub map: &'a Map,
    pub known: &'a Known,
    /// The file of the map.
    pub text: &'a str,
}

/// What people chose to see of it.
pub struct Wanted<'a> {
    pub search: &'a str,
    pub by_links: bool,
    /// Whether a row is open, by its key, and by what it is if nobody clicked it.
    pub is_open: &'a dyn Fn(u64, bool) -> bool,
}

const SECTION: &str = "Click to close or open this section";
const HAS_PLACE: &str = "Shows its properties. A double click also moves the camera to it.";
const NO_PLACE: &str = "Shows its properties. The map gives it no place, so no view shows it.";
const SHAPE: &str = "Selects this. A double click also moves the camera to it.";
const LOOPS: &str = "This one is already above it, so the links go around in a circle.";

pub fn rows(source: &Source, wanted: &Wanted) -> Vec<Row> {
    let mut builder = Builder::new(source, wanted);
    if wanted.by_links {
        builder.by_links();
    } else {
        builder.by_type();
        builder.models();
        builder.paths();
        builder.lights();
        builder.player_starts();
        builder.light_of_the_world();
    }
    builder.rows
}

/// The key of a row in another one.
fn inside(parent: u64, id: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    (parent, id).hash(&mut hasher);
    hasher.finish()
}

fn name_of(entity: &Entity) -> Option<&str> {
    let mut properties = entity.properties.iter();
    let (_, name) = properties.find(|(name, _)| name == "name")?;
    Some(name)
}

/// An entity as every row shows it.
struct Described {
    /// No other entity has the same.
    id: u64,
    name: String,
    is_faint: bool,
    label: String,
    color: Color32,
    icon: Icon,
    has_place: bool,
    is_found: bool,
}

struct Builder<'a> {
    source: &'a Source<'a>,
    wanted: &'a Wanted<'a>,
    /// Of the search, in small letters.
    words: Vec<String>,
    entities: Vec<Described>,
    movers: HashMap<usize, &'a Mover>,
    problems: HashMap<usize, String>,
    rows: Vec<Row>,
}

impl<'a> Builder<'a> {
    fn new(source: &'a Source<'a>, wanted: &'a Wanted<'a>) -> Self {
        let Source { map, known, .. } = *source;
        let mut problems: HashMap<usize, String> = HashMap::new();
        for (entity, problem) in &known.problems {
            let all = problems.entry(*entity).or_default();
            if !all.is_empty() {
                all.push('\n');
            }
            all.push_str(problem);
        }
        for model in map.models.iter().filter(|model| model.shape.is_none()) {
            // Its own row can be closed.
            if let Some(mover) = model.mover {
                let all = problems.entry(map.movers[mover].entity).or_default();
                if !all.is_empty() {
                    all.push('\n');
                }
                all.push_str(&missing(model));
            }
        }
        let words = wanted.search.split_whitespace();
        let mut builder = Self {
            source,
            wanted,
            words: words.map(str::to_lowercase).collect(),
            entities: Vec::new(),
            movers: map.movers.iter().map(|m| (m.entity, m)).collect(),
            problems,
            rows: Vec::new(),
        };
        let with_lights: HashSet<usize> = map.lights.iter().filter_map(|l| l.entity).collect();
        let mut same: HashMap<(&str, Option<&str>), usize> = HashMap::new();
        for (i, entity) in map.entities.iter().enumerate() {
            let own_name = name_of(entity);
            let count = same.entry((&entity.type_name, own_name)).or_default();
            *count += 1;
            let name = match own_name {
                Some(name) => name.into(),
                None => format!("unnamed {count}"),
            };
            let label = format!("{} {name}", entity.type_name);
            let has_shapes = builder.movers.contains_key(&i) || with_lights.contains(&i);
            let bounds = place(entity).filter(|_| !has_shapes);
            let has_size = bounds.is_some_and(|(min, max)| min != max);
            let known = known.types.get(&entity.type_name);
            // As their marks in the 3D view.
            let kind = match known.is_some_and(makes_sound) && !has_size {
                true => Kind::Sound,
                false => Kind::Entity,
            };
            builder.entities.push(Described {
                id: inside(*count as u64, (&entity.type_name, own_name)),
                name,
                is_faint: own_name.is_none(),
                is_found: builder.is_found(&label),
                label,
                color: color(kind),
                icon: icon_of(known),
                has_place: has_shapes || bounds.is_some(),
            });
        }
        builder
    }

    /// Whether a text has every word of the search.
    fn is_found(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.words.iter().all(|word| text.contains(word))
    }

    /// Returns its key if it is open.
    fn section(&mut self, icon: Icon, color: Color32, name: &str, count: usize) -> Option<u64> {
        let key = inside(0, name);
        let is_open = (self.wanted.is_open)(key, true);
        self.rows.push(Row {
            key,
            depth: 0,
            is_open: Some(is_open),
            item: None,
            icon: Some(icon),
            color,
            name: name.into(),
            is_faint: false,
            note: count.to_string(),
            label: format!("{name} ({count})"),
            problem: None,
            hint: SECTION,
        });
        is_open.then_some(key)
    }

    fn entity(&self, i: usize, key: u64, depth: usize) -> Row {
        let known = &self.entities[i];
        Row {
            key,
            depth,
            is_open: None,
            item: Some(Item::Entity(i)),
            icon: Some(known.icon),
            color: known.color,
            name: known.name.clone(),
            is_faint: known.is_faint,
            note: String::new(),
            label: known.label.clone(),
            problem: self.problems.get(&i).cloned(),
            hint: if known.has_place { HAS_PLACE } else { NO_PLACE },
        }
    }

    fn by_type(&mut self) {
        let Source { map, known, text } = *self.source;
        let mut sections: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, entity) in map.entities.iter().enumerate() {
            if self.entities[i].is_found {
                sections.entry(&entity.type_name).or_default().push(i);
            }
        }
        let lines: Vec<&str> = text.lines().collect();
        for (name, all) in sections {
            let known = known.types.get(name);
            let kind = match known.is_some_and(makes_sound) {
                true => Kind::Sound,
                false => Kind::Entity,
            };
            let section = self.section(icon_of(known), color(kind), name, all.len());
            for i in all.into_iter().filter(|_| section.is_some()) {
                let key = inside(section.unwrap_or_default(), self.entities[i].id);
                let mut row = self.entity(i, key, 1);
                if !self.entities[i].has_place {
                    row.note = "no place".into();
                }
                let brushes = self.movers.get(&i).into_iter().flat_map(|m| &m.brushes);
                let mut shapes: Vec<usize> = brushes.filter_map(|brush| brush.line).collect();
                let owner = |mover: usize| map.movers[mover].entity;
                let models = map.models.iter();
                let models = models.filter(|model| model.mover.map(owner) == Some(i));
                shapes.extend(models.filter_map(|model| model.line));
                let lights = map.lights.iter().filter(|light| light.entity == Some(i));
                shapes.extend(lights.filter_map(|light| light.line));
                let forces = map.volumes.iter();
                let forces =
                    forces.filter(|v| v.mover.map(owner) == Some(i) || v.switch == Some(i));
                shapes.extend(forces.filter_map(|force| force.line));
                // One line can make several.
                shapes.dedup();
                let is_open = !shapes.is_empty() && (self.wanted.is_open)(key, false);
                row.is_open = (!shapes.is_empty()).then_some(is_open);
                self.rows.push(row);
                for line in shapes.into_iter().filter(|_| is_open) {
                    let model = map.models.iter().find(|model| model.line == Some(line));
                    let said = lines.get(line - 1).and_then(|text| map_text::kind(text));
                    let name = match model {
                        Some(model) => format!("model {}, line {line}", model.name),
                        None => format!("{}, line {line}", said.unwrap_or("shape")),
                    };
                    self.rows.push(Row {
                        key: inside(key, line),
                        depth: 2,
                        is_open: None,
                        item: Some(Item::Shape { entity: i, line }),
                        icon: None,
                        color: Color32::GRAY,
                        label: name.clone(),
                        name,
                        is_faint: false,
                        note: String::new(),
                        problem: model.filter(|m| m.shape.is_none()).map(missing),
                        hint: SHAPE,
                    });
                }
            }
        }
    }

    /// A section with things that only have a number.
    fn numbered(
        &mut self,
        title: &str,
        icon: Icon,
        kind: Kind,
        all: Vec<(Item, Icon, Color32, String)>,
    ) {
        let is_found = |name: &str| self.is_found(&format!("{title} {name}"));
        let all: Vec<_> = all
            .into_iter()
            .filter(|(.., name)| is_found(name))
            .collect();
        if all.is_empty() {
            return;
        }
        let Some(section) = self.section(icon, color(kind), title, all.len()) else {
            return;
        };
        let rows = all.into_iter().map(|(item, icon, color, name)| Row {
            key: inside(section, &name),
            depth: 1,
            is_open: None,
            item: Some(item),
            icon: Some(icon),
            color,
            label: name.clone(),
            name,
            is_faint: false,
            note: String::new(),
            problem: None,
            hint: HAS_PLACE,
        });
        self.rows.extend(rows);
    }

    /// Those of entities are below them.
    fn models(&mut self) {
        const TITLE: &str = "Models";
        let models = self.source.map.models.iter().enumerate();
        let models = models.filter(|(_, model)| model.mover.is_none());
        let models = models.filter(|(_, m)| self.is_found(&format!("{TITLE} {}", m.name)));
        let models: Vec<_> = models.collect();
        if models.is_empty() {
            return;
        }
        let Some(section) = self.section(Icon::Package, Color32::GRAY, TITLE, models.len()) else {
            return;
        };
        let mut same: HashMap<&str, usize> = HashMap::new();
        for (i, model) in models {
            let count = same.entry(&model.name).or_default();
            *count += 1;
            let line = model.line.map(|line| format!("line {line}"));
            let line = line.unwrap_or_default();
            self.rows.push(Row {
                key: inside(section, (&model.name, *count)),
                depth: 1,
                is_open: None,
                item: Some(Item::Model(i)),
                icon: Some(Icon::Package),
                color: Color32::GRAY,
                name: model.name.clone(),
                is_faint: false,
                label: format!("model {}, {line}", model.name),
                note: line,
                problem: model.shape.is_none().then(|| missing(model)),
                hint: HAS_PLACE,
            });
        }
    }

    fn paths(&mut self) {
        const TITLE: &str = "Paths";
        let paths = self.source.map.paths.iter().enumerate();
        let paths = paths.filter(|(_, path)| self.is_found(&format!("{TITLE} {}", path.name)));
        let paths: Vec<_> = paths.collect();
        if paths.is_empty() {
            return;
        }
        let color = color(Kind::Path);
        let Some(section) = self.section(Icon::Path, color, TITLE, paths.len()) else {
            return;
        };
        for (i, path) in paths {
            self.rows.push(Row {
                key: inside(section, &path.name),
                depth: 1,
                is_open: None,
                item: Some(Item::Path(i)),
                icon: Some(Icon::Path),
                color,
                name: path.name.clone(),
                is_faint: false,
                label: format!("path {}", path.name),
                note: meters(path.path.length()),
                problem: None,
                hint: HAS_PLACE,
            });
        }
    }

    /// Those of entities are below them.
    fn lights(&mut self) {
        let lights = self.source.map.lights.iter().enumerate();
        let lights = lights.filter(|(_, light)| light.entity.is_none());
        let lights = lights.map(|(i, light)| {
            let (icon, name) = match light.cone {
                Some(_) => (Icon::Spotlight, "spotlight"),
                None => (Icon::Light, "light"),
            };
            let name = format!("{name} {}", i + 1);
            (Item::Light(i), icon, color_of_light(light.color), name)
        });
        self.numbered("Lights", Icon::Light, Kind::Light, lights.collect());
    }

    fn player_starts(&mut self) {
        let starts = 0..self.source.map.spawns.len();
        let starts = starts.map(|i| {
            let name = format!("player start {}", i + 1);
            (Item::Spawn(i), Icon::User, color(Kind::PlayerStart), name)
        });
        let kind = Kind::PlayerStart;
        self.numbered("Player starts", Icon::User, kind, starts.collect());
    }

    fn light_of_the_world(&mut self) {
        const TITLE: &str = "Light of the world";
        let found = WORLD.iter().zip([Icon::Sun, Icon::Cloud, Icon::SunDim]);
        let found = found.filter(|((_, name, ..), _)| self.is_found(&format!("{TITLE} {name}")));
        let is_there = |kind| find_world(self.source.text, kind).is_some();
        let found: Vec<_> = found.map(|(w, icon)| (w, icon, is_there(w.0))).collect();
        if found.is_empty() {
            return;
        }
        let count = found.iter().filter(|(.., is_there)| *is_there).count();
        let color = color(Kind::Sun);
        let Some(section) = self.section(Icon::Sun, color, TITLE, count) else {
            return;
        };
        for (&(kind, name, add, _), icon, is_there) in found {
            let (name, hint) = match is_there {
                true => (name.into(), "Shows its values in Properties"),
                false => (
                    format!("+ {add}"),
                    "The map has none. Click to add it, and change it in Properties.",
                ),
            };
            self.rows.push(Row {
                key: inside(section, kind),
                depth: 1,
                is_open: None,
                item: Some(Item::World(kind)),
                icon: is_there.then_some(icon),
                color,
                label: name.clone(),
                name,
                is_faint: !is_there,
                note: String::new(),
                problem: None,
                hint,
            });
        }
    }

    /// From what starts others to what they start. Something that several start is under
    /// each of them, but only the first one is open, so there are never many more rows than
    /// links, however they go in circles.
    fn by_links(&mut self) {
        let links = self.source.known.links();
        let count = self.entities.len();
        let (mut is_linked, mut is_started) = (vec![false; count], vec![false; count]);
        let mut starters: Vec<Vec<usize>> = vec![Vec::new(); count];
        for &(from, to) in links {
            (is_linked[from], is_linked[to]) = (true, true);
            is_started[to] |= from != to;
            starters[to].push(from);
        }
        // What was found, and what leads there.
        let found = (0..count).filter(|i| self.entities[*i].is_found);
        let mut is_kept = vec![false; count];
        mark(&mut is_kept, found.collect(), |i| starters[i].clone());
        let targets = |from: usize| {
            let all = links.range((from, 0)..=(from, usize::MAX));
            all.map(|(_, to)| *to).filter(|to| is_kept[*to]).collect()
        };
        // If nothing starts a circle from outside, one of those in it comes first.
        let first = (0..count).filter(|i| is_linked[*i] && !is_started[*i]);
        let rest = last_to_first(count, targets).into_iter();
        let rest = rest.filter(|i| is_linked[*i]);
        let mut is_reached = vec![false; count];
        let mut is_expanded = HashSet::new();
        for i in first.chain(rest).filter(|i| is_kept[*i]) {
            if !is_reached[i] {
                mark(&mut is_reached, vec![i], targets);
                self.branch(i, &targets, &mut is_expanded);
            }
        }
        let alone = (0..count).filter(|i| !is_linked[*i] && is_kept[*i]);
        let alone: Vec<usize> = alone.collect();
        if alone.is_empty() {
            return;
        }
        let color = Color32::GRAY;
        if let Some(section) = self.section(Icon::List, color, "Not linked", alone.len()) {
            for i in alone {
                let key = inside(section, self.entities[i].id);
                self.leaf(i, key, 1);
            }
        }
    }

    /// With its type, because the sections don't say it.
    fn leaf(&mut self, i: usize, key: u64, depth: usize) -> &mut Row {
        let mut row = self.entity(i, key, depth);
        row.note = self.source.map.entities[i].type_name.clone();
        self.rows.push(row);
        self.rows.last_mut().expect("it was just added")
    }

    fn branch(
        &mut self,
        root: usize,
        targets: &impl Fn(usize) -> Vec<usize>,
        is_expanded: &mut HashSet<usize>,
    ) {
        /// Without recursion, because links can go very deep.
        enum Step {
            Enter { i: usize, parent: u64, depth: usize },
            Leave(usize),
        }
        let mut above = HashSet::new();
        let (i, parent, depth) = (root, 1, 0);
        let mut steps = vec![Step::Enter { i, parent, depth }];
        while let Some(step) = steps.pop() {
            let (i, parent, depth) = match step {
                Step::Enter { i, parent, depth } => (i, parent, depth),
                Step::Leave(i) => {
                    above.remove(&i);
                    continue;
                }
            };
            let key = inside(parent, self.entities[i].id);
            let row = self.leaf(i, key, depth);
            if above.contains(&i) {
                (row.note, row.hint) = ("loops back".into(), LOOPS);
                continue;
            }
            let inner = targets(i);
            if inner.is_empty() {
                continue;
            }
            let is_open = (self.wanted.is_open)(key, !is_expanded.contains(&i));
            self.rows.last_mut().expect("the same").is_open = Some(is_open);
            if is_open {
                is_expanded.insert(i);
                above.insert(i);
                steps.push(Step::Leave(i));
                let (parent, depth) = (key, depth + 1);
                let inner = inner.into_iter().rev();
                steps.extend(inner.map(|i| Step::Enter { i, parent, depth }));
            }
        }
    }
}

/// All numbers, so that whatever leads to another one without a way back is before it.
fn last_to_first(count: usize, next: impl Fn(usize) -> Vec<usize>) -> Vec<usize> {
    let mut is_known = vec![false; count];
    let mut done = Vec::new();
    for first in 0..count {
        // Each comes a second time once everything after it is done.
        let mut steps = vec![(first, false)];
        while let Some((i, is_done)) = steps.pop() {
            if is_done {
                done.push(i);
            } else if !std::mem::replace(&mut is_known[i], true) {
                steps.push((i, true));
                steps.extend(next(i).into_iter().map(|i| (i, false)));
            }
        }
    }
    done.reverse();
    done
}

/// Marks these and everything that `next` leads to from them.
fn mark(marks: &mut [bool], mut from: Vec<usize>, next: impl Fn(usize) -> Vec<usize>) {
    while let Some(i) = from.pop() {
        if !std::mem::replace(&mut marks[i], true) {
            from.extend(next(i));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn known(lines: &str) -> (Known, Map, String) {
        let text = format!("isotope-map 1\nspawn at 0 0 0\n{lines}");
        let map = map_text::parse(text.as_bytes()).unwrap();
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        (
            Known::new(registry.take().unwrap(), &map, &Default::default()),
            map,
            text,
        )
    }

    /// The rows as text, with what is open, and the notes.
    fn list(
        (known, map, text): &(Known, Map, String),
        (search, by_links): (&str, bool),
        is_open: &dyn Fn(u64, bool) -> bool,
    ) -> Vec<String> {
        let wanted = Wanted {
            search,
            by_links,
            is_open,
        };
        let rows = rows(&Source { map, known, text }, &wanted);
        let row = |row: Row| {
            let open = match row.is_open {
                Some(true) => "- ",
                Some(false) => "+ ",
                None => "",
            };
            let problem = if row.problem.is_some() { " !" } else { "" };
            let line = format!(
                "{}{open}{} [{}]{problem}",
                "  ".repeat(row.depth),
                row.name,
                row.note
            );
            line.replace(" []", "")
        };
        rows.into_iter().map(row).collect()
    }

    fn at_first(_: u64, first: bool) -> bool {
        first
    }

    const HALL: &str = "light at 0 0 2 radius 3\n\
        entity relay  target \"hall nobody\"\n\
        entity door  name hall\n\
        box min 4 0 0 max 6 2 2 texture a entity hall\n\
        box min 4 0 2 max 6 2 3 texture a entity hall\n\
        entity relay  target hall\n\
        ambient 9 9 9";

    #[test]
    fn everything_is_in_a_section_with_others_of_its_type() {
        let map = known(HALL);
        let mut expected = vec![
            "- door [1]",
            "  + hall",
            "- relay [2]",
            "  unnamed 1 [no place] !",
            "  unnamed 2 [no place]",
            "- Lights [1]",
            "  light 1",
            "- Player starts [1]",
            "  player start 1",
            "- Light of the world [1]",
            "  + Add a sun",
            "  + Add light from the sky",
            "  Ambient light",
        ];
        assert_eq!(list(&map, ("", false), &at_first), expected);
        expected[1] = "  - hall";
        expected.splice(2..2, ["    box, line 6", "    box, line 7"]);
        assert_eq!(list(&map, ("", false), &|_, _| true), expected);
        let closed = list(&map, ("", false), &|_, _| false);
        assert_eq!(closed.len(), 5, "{closed:?}");
        assert!(closed.iter().all(|row| row.starts_with("+ ")));
    }

    #[test]
    fn models_have_a_section_or_are_below_their_entity() {
        let (types, mut map, text) = known(
            "model barrel at 1 0 0\nmodel barrel at 2 0 0\nmodel lost at 3 0 0\n\
             entity door name gate\nmodel barrel at 4 0 0 entity gate\n\
             model lost at 5 0 0 entity gate",
        );
        let shape = map_api::ModelShape {
            min: glam::Vec3::ZERO,
            max: glam::Vec3::ONE,
            opaque: Vec::new(),
        };
        let barrels = map.models.iter_mut().filter(|model| model.name == "barrel");
        barrels.for_each(|model| model.shape = Some(shape.clone().into()));
        let map = (types, map, text);
        let all = list(&map, ("", false), &|_, _| true);
        let expected = [
            "- door [1]",
            "  - gate !",
            "    model barrel, line 7",
            "    model lost, line 8 !",
            "- Models [3]",
            "  barrel [line 3]",
            "  barrel [line 4]",
            "  lost [line 5] !",
        ];
        assert_eq!(all[..8], expected);
        let found = list(&map, ("models lost", false), &at_first);
        assert_eq!(found, ["- Models [1]", "  lost [line 5] !"]);
    }

    #[test]
    fn a_switched_light_is_below_its_entity() {
        let map = known(
            "entity lamp name hall\nlight at 0 0 2 radius 3 entity hall\nlight at 1 0 2 radius 3",
        );
        let all = list(&map, ("", false), &|_, _| true);
        let expected = [
            "- lamp [1]",
            "  - hall",
            "    light, line 4",
            "- Lights [1]",
            "  light 2",
        ];
        assert_eq!(all[..5], expected);
    }

    #[test]
    fn a_search_finds_names_and_types() {
        let map = known(HALL);
        let find = |words, by_links| list(&map, (words, by_links), &at_first);
        assert_eq!(find("HAL oor", false), ["- door [1]", "  + hall"]);
        assert_eq!(find("starts", false).len(), 2);
        assert_eq!(find("sun", false).len(), 2);
        assert_eq!(find("no such thing", false), [""; 0]);
        // With what leads there, but not with what it leads to.
        let tree = ["- unnamed 1 [relay] !", "  hall [door]"];
        assert_eq!(find("hall", true)[..2], tree);
        assert_eq!(find("unnamed 2", true), ["unnamed 2 [relay]"]);
    }

    #[test]
    fn links_are_a_tree_and_circles_end() {
        let map = known(
            "entity relay  name after  target end\n\
             entity relay  name end  target nobody\n\
             entity relay  name a  target \"b own\"\n\
             entity relay  name b  target \"c hall\"\n\
             entity relay  name c  target b\n\
             entity relay  name own  target own\n\
             entity relay  name x  target \"y b after\"\n\
             entity relay  name y  target \"x\"\n\
             entity door  name hall\n\
             entity stop  name far",
        );
        let expected = [
            "- a [relay]",
            "  - b [relay]",
            "    - c [relay]",
            "      b [loops back]",
            "    hall [door] !",
            "  - own [relay]",
            "    own [loops back]",
            "- x [relay]",
            "  - after [relay]",
            "    end [relay] !",
            "  + b [relay]",
            "  - y [relay]",
            "    x [loops back]",
            "- Not linked [1]",
            "  far [stop]",
        ];
        assert_eq!(list(&map, ("", true), &at_first), expected);
        // What was closed because it is elsewhere too can be opened.
        let open = list(&map, ("", true), &|_, _| true);
        assert_eq!(
            open[10..13],
            ["  - b [relay]", "    - c [relay]", "      b [loops back]"]
        );
    }

    #[test]
    fn hostile_links_make_no_endless_tree() {
        let everything = "entity relay  name a  target a\n".repeat(8192);
        let chain = (0..4000).map(|i| format!("entity relay  name r{i}  target r{}\n", i + 1));
        for lines in [everything, chain.collect()] {
            let map = known(&lines);
            let start = Instant::now();
            let tree = list(&map, ("", true), &at_first);
            assert!((4000..20_000).contains(&tree.len()), "{}", tree.len());
            assert!(start.elapsed() < Duration::from_secs(5));
        }
    }

    #[test]
    fn every_type_of_a_module_has_an_icon_of_its_own() {
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        let types: world::EntityTypes = registry.take().unwrap();
        for known in types.iter() {
            let icon = known.icon().and_then(Icon::from_name);
            assert!(icon.is_some(), "{}: {:?}", known.name(), known.icon());
        }
    }
}
