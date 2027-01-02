// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lines of a map that are used again: copied beside themselves, or saved in a file of
//! their own and placed in any map. `docs/maps.md` describes the file.

use crate::aim::brushes;
use crate::line::{ShapeLine, without_comment};
use crate::path::with_followers;
use editor_api::marks;
use glam::Vec3;
use map_api::{Brush, Entity, Format, Map, MapError, Mark, PlacedModel, Sprite};
use std::collections::{BTreeSet, HashMap, HashSet};
use world::{EntityTypes, Meaning, Role, Value};

const FIRST_LINE: &str = "isotope-group 1";
pub const MAX_GROUP_BYTES: usize = 1 << 20;
/// Of a name before its new number, in bytes. A value in a map has a limit too.
const MAX_BASE: usize = 1000;
/// The same for a path, whose whole name has at most 64.
const MAX_PATH_BASE: usize = 56;
/// The middle of a group is at a multiple of this, in metres, like what is placed.
const GRID: f32 = 0.25;

/// Shapes, models, water, ladders, forces, lights, sprites, marks, player starts, paths and
/// entities, around the point 0 0 0.
pub struct Group {
    map: Map,
    text: String,
    /// The numbers of those that say something.
    lines: Vec<usize>,
}

impl Group {
    /// Makes the file of a group from these lines of a map. Shapes, models, marks, lights and
    /// forces bring their entities, what follows a path brings the path, also an entity such as a train, and a
    /// path what follows it.
    pub fn save(
        lines: &[usize],
        map: &Map,
        text: &str,
        format: Format,
        types: &EntityTypes,
    ) -> Result<String, MapError> {
        let can_be_used = members(map);
        if let Some(line) = lines.iter().find(|line| !can_be_used.contains(line)) {
            return Err(not_a_member(*line));
        }
        let mut lines = BTreeSet::from_iter(lines.iter().copied());
        let owners = parts(map).chain(switched(map));
        let owners = owners.filter(|(line, _)| is_on(*line, &lines));
        let owners: Vec<_> = owners.filter_map(|(_, entity)| entity.line).collect();
        lines.extend(owners);
        lines.extend(paths_of_entities(map, &lines, types));
        let lines = with_paths(map, &with_followers(map, &lines));
        let origin = bounds(map, &lines).map_or(Vec3::ZERO, |(min, max)| {
            let middle = ((min + max) / 2.0 / GRID).round() * GRID;
            middle.with_z(min.z)
        });
        let mut file = String::from(FIRST_LINE) + "\n";
        for (_, line) in numbered(text).filter(|(i, _)| lines.contains(i)) {
            file += &ShapeLine::new(line).map_or(line.into(), |l| l.moved_with_others(-origin));
            file += "\n";
        }
        // The numbers are rounded a little differently there.
        Self::read(file.as_bytes(), format).map_err(|error| MapError {
            line: None,
            ..error
        })?;
        Ok(file)
    }

    /// Reads the file of a group, which can come from a stranger.
    pub fn read(bytes: &[u8], format: Format) -> Result<Self, MapError> {
        let whole = |message: &str| mistake(None, message, None);
        if bytes.len() > MAX_GROUP_BYTES {
            return Err(whole("the file is too large"));
        }
        let text = std::str::from_utf8(bytes).map_err(|_| whole("the file is not UTF-8 text"))?;
        let mut lines = numbered(text).filter(|(_, line)| !is_empty(line));
        let fix = Some("start the file with the line: isotope-group 1");
        let (first, header) = lines
            .next()
            .ok_or_else(|| mistake(None, "the file is empty", fix))?;
        if !without_comment(header)
            .split_whitespace()
            .eq(FIRST_LINE.split(' '))
        {
            let message = "the first line must be \"isotope-group 1\"";
            return Err(mistake(Some(first), message, fix));
        }
        let lines: Vec<usize> = lines.map(|(i, _)| i).collect();

        // As a map, with every line where it is in the file, and a player start behind.
        let mut map: Vec<&str> = text.lines().collect();
        let header = format!("{} 1", format.name);
        map[first - 1] = &header;
        map.push("spawn at 0 0 0");
        let end = map.len();
        let mut map = (format.parse)(map.join("\n").as_bytes()).map_err(|error| MapError {
            line: error.line.filter(|line| *line < end),
            ..error
        })?;
        map.spawns.retain(|spawn| spawn.line != Some(end));
        let members = members(&map);
        if let Some(line) = lines.iter().find(|line| !members.contains(line)) {
            return Err(not_a_member(*line));
        }
        if lines.is_empty() {
            return Err(whole("there is nothing in the group"));
        }
        Ok(Self {
            map,
            text: text.into(),
            lines,
        })
    }

    /// What it has, as a map without the rest.
    pub fn map(&self) -> &Map {
        &self.map
    }

    /// Its lines at another place, for this map.
    pub fn placed(&self, at: Vec3, into: &Map, types: &EntityTypes) -> Vec<String> {
        copies(&self.lines, (&self.map, &self.text), at, into, types)
    }
}

/// Lines of one map for use in the same or another one. Entities and paths get names that
/// are still free there, and what refers to them inside of these lines follows.
pub fn copies(
    lines: &[usize],
    (from, text): (&Map, &str),
    by: Vec3,
    into: &Map,
    types: &EntityTypes,
) -> Vec<String> {
    copies_with(lines, (from, text), by, &mut Names::new(into), types)
}

/// The same for one of several copies, which share their `names`.
pub fn copies_with<'a>(
    lines: &[usize],
    (from, text): (&'a Map, &str),
    by: Vec3,
    Names { entities, paths }: &mut Names<'a>,
    types: &EntityTypes,
) -> Vec<String> {
    let lines: BTreeSet<usize> = lines.iter().copied().collect();
    paths.new.clear();
    let own_paths = from.paths.iter().filter(|path| is_on(path.line, &lines));
    let is_own_path: HashSet<&str> = own_paths.clone().map(|path| path.name.as_str()).collect();
    let path_names = from.paths.iter().map(|path| (path.line, &path.name));
    let followers = from.followers.iter();
    let followers = followers.map(|f| (f.line, &from.paths[f.path].name));
    let path_names: HashMap<_, _> = path_names.chain(followers).collect();
    let names = entities;
    names.new.clear();
    let entities = from.entities.iter().filter(|e| is_on(e.line, &lines));
    let own = entities.clone().filter_map(|e| name_of(&e.properties));
    let is_own: HashSet<&str> = own.clone().collect();
    // What a link to the outside says must not become the name of a copy.
    for entity in entities.clone() {
        for (property, value) in &entity.properties {
            let outside: Vec<&str> = match kind(types, &entity.type_name, property) {
                Some(Kind::Name) => vec![value],
                Some(Kind::Links) => value.split_whitespace().collect(),
                Some(Kind::Path) => {
                    if !is_own_path.contains(value.as_str()) {
                        paths.taken.insert(value.clone());
                    }
                    continue;
                }
                None => continue,
            };
            let outside = outside.into_iter().filter(|name| !is_own.contains(name));
            names.taken.extend(outside.map(String::from));
        }
    }
    own.for_each(|name| names.add(name, MAX_BASE));
    own_paths.for_each(|path| paths.add(&path.name, MAX_PATH_BASE));
    let entities: HashMap<_, _> = entities.map(|entity| (entity.line, entity)).collect();
    let owners = parts(from).map(|(line, owner)| (line, name_of(&owner.properties)));
    let owners: HashMap<_, _> = owners.collect();
    let switches = switched(from).map(|(line, switch)| (line, name_of(&switch.properties)));
    let switches: HashMap<_, _> = switches.collect();

    let copy = |(i, line): (usize, &str)| {
        let Some(shape) = ShapeLine::new(line) else {
            return line.into();
        };
        let mut line = shape.moved_with_others(by);
        if let Some(new) = path_names.get(&Some(i)).and_then(|old| paths.get(old)) {
            line = ShapeLine::new(&line).map_or(line.clone(), |shape| shape.with_path_name(new));
        }
        let Some(shape) = ShapeLine::new(&line) else {
            return line;
        };
        if let Some(entity) = entities.get(&Some(i)) {
            let values = entity.properties.iter().enumerate();
            let new = values.filter_map(|(i, (property, value))| {
                let new = match kind(types, &entity.type_name, property)? {
                    Kind::Name => names.get(value)?.to_owned(),
                    Kind::Path => paths.get(value)?.to_owned(),
                    Kind::Links => {
                        let words = value.split_whitespace();
                        words.clone().find_map(|word| names.get(word))?;
                        let new = |word| names.get(word).unwrap_or(word);
                        words.map(new).collect::<Vec<_>>().join(" ")
                    }
                };
                Some((i, new))
            });
            return shape.with_values(new.collect());
        }
        let owner = owners.get(&Some(i)).copied().flatten();
        let line = match owner.and_then(|owner| names.get(owner)) {
            Some(new) => shape.with_owner(Some(new)),
            None => line,
        };
        let switch = switches.get(&Some(i)).copied().flatten();
        let new = switch.and_then(|switch| names.get(switch));
        match new.zip(ShapeLine::new(&line)) {
            Some((new, shape)) => shape.with_switch(new),
            None => line,
        }
    };
    let lines = numbered(text).filter(|(i, _)| lines.contains(i));
    lines.map(copy).collect()
}

/// What the value of a property says.
pub enum Kind {
    /// The name of one entity, its own or another.
    Name,
    /// The names of any number of entities.
    Links,
    /// The name of a path.
    Path,
}

pub fn kind(types: &EntityTypes, type_name: &str, property: &str) -> Option<Kind> {
    if property == "name" {
        return Some(Kind::Name);
    }
    let mut properties = types.get(type_name)?.properties().iter();
    let property = properties.find(|p| p.name == property)?;
    match (property.role, &property.default) {
        (Role::Links, _) => Some(Kind::Links),
        (Role::Setting, Value::Entity(_)) => Some(Kind::Name),
        (Role::Setting, _) if property.allows.meaning == Some(Meaning::Path) => Some(Kind::Path),
        _ => None,
    }
}

/// Names for the entities and paths of a copy.
pub struct Names<'a> {
    entities: Free<'a>,
    paths: Free<'a>,
}

impl Names<'_> {
    pub fn new(into: &Map) -> Self {
        let entities = into.entities.iter().filter_map(|e| name_of(&e.properties));
        let paths = into.paths.iter().map(|path| path.name.as_str());
        Self {
            entities: Free::new(entities),
            paths: Free::new(paths),
        }
    }
}

/// Names for things of one kind.
struct Free<'a> {
    taken: HashSet<String>,
    /// By the old ones.
    new: HashMap<&'a str, String>,
    /// The number to try next, by what comes before it.
    next: HashMap<&'a str, usize>,
}

impl<'a> Free<'a> {
    fn new<'b>(taken: impl Iterator<Item = &'b str>) -> Self {
        Self {
            taken: taken.map(String::from).collect(),
            new: HashMap::new(),
            next: HashMap::new(),
        }
    }

    /// Gives a copy of `old` a name. Before its number are at most `longest` bytes.
    fn add(&mut self, old: &'a str, longest: usize) {
        if self.new.contains_key(old) {
            return;
        }
        let mut name = old.to_owned();
        if self.taken.contains(old) {
            let base = match old.rsplit_once('-') {
                Some((base, number)) if number.parse::<usize>().is_ok() => base,
                _ => old,
            };
            let base = &base[..base.floor_char_boundary(longest)];
            let next = self.next.entry(base).or_insert(1);
            while self.taken.contains(&name) {
                *next += 1;
                name = format!("{base}-{next}");
            }
        }
        self.taken.insert(name.clone());
        self.new.insert(old, name);
    }

    /// None if the name stays.
    fn get(&self, old: &str) -> Option<&str> {
        let new = self.new.get(old).map(String::as_str);
        new.filter(|new| *new != old)
    }
}

pub fn name_of(properties: &[(String, String)]) -> Option<&str> {
    let (_, name) = properties.iter().find(|(property, _)| property == "name")?;
    Some(name.as_str()).filter(|name| !name.is_empty())
}

/// These lines and those of the paths that they follow.
pub fn with_paths(map: &Map, lines: &BTreeSet<usize>) -> BTreeSet<usize> {
    let followed = lines.iter().filter_map(|line| map.followed_by(*line)?.line);
    followed.chain(lines.iter().copied()).collect()
}

/// The lines of the paths that the entities on these lines name.
fn paths_of_entities(map: &Map, lines: &BTreeSet<usize>, types: &EntityTypes) -> Vec<usize> {
    let entities = map.entities.iter().filter(|e| is_on(e.line, lines));
    let named = entities.flat_map(|entity| {
        let values = entity.properties.iter();
        let is_path = |property: &str| {
            let kind = kind(types, &entity.type_name, property);
            matches!(kind, Some(Kind::Path))
        };
        let values = values.filter(move |(property, _)| is_path(property));
        values.map(|(_, value)| value.as_str())
    });
    let named: HashSet<&str> = named.collect();
    let paths = map.paths.iter();
    let paths = paths.filter(|path| named.contains(path.name.as_str()));
    paths.filter_map(|path| path.line).collect()
}

/// The line of every force and water that an entity switches, and that entity. They stay where
/// they are when it moves.
pub fn switched(map: &Map) -> impl Iterator<Item = (Option<usize>, &Entity)> {
    let volumes = map.volumes.iter();
    volumes.filter_map(|volume| Some((volume.line, &map.entities[volume.switch?])))
}

/// The line of every shape, model, mark, light and force that belongs to an entity, and that entity.
pub fn parts(map: &Map) -> impl Iterator<Item = (Option<usize>, &Entity)> {
    let shapes = map.movers.iter().flat_map(|mover| {
        let entity = &map.entities[mover.entity];
        mover.brushes.iter().map(move |brush| (brush.line, entity))
    });
    let models = map.models.iter().filter_map(|model| {
        let mover = &map.movers[model.mover?];
        Some((model.line, &map.entities[mover.entity]))
    });
    let marks = map.marks.iter().filter_map(|mark| {
        let mover = &map.movers[mark.mover?];
        Some((mark.line, &map.entities[mover.entity]))
    });
    let lights = map.lights.iter();
    let lights = lights.filter_map(|light| Some((light.line, &map.entities[light.entity?])));
    let forces = map.volumes.iter().filter_map(|force| {
        let mover = &map.movers[force.mover?];
        Some((force.line, &map.entities[mover.entity]))
    });
    let all = shapes.chain(models).chain(marks);
    all.chain(lights).chain(forces)
}

/// The box around all that these lines make. Of a model whose file nobody has loaded, it
/// has only the place.
pub fn bounds(map: &Map, lines: &BTreeSet<usize>) -> Option<(Vec3, Vec3)> {
    let shapes = brushes(map).filter(|brush| is_on(brush.line, lines));
    let marks = marks(map).into_iter().filter(|m| is_on(m.line, lines));
    let volumes = map.volumes.iter().filter(|v| is_on(v.line, lines));
    let volumes = volumes.map(|v| (v.min, v.max));
    let paths = map.paths.iter().filter(|path| is_on(path.line, lines));
    let points = paths.flat_map(|path| path.path.points());
    let points = points.map(|point| (point.place, point.place));
    let all = shapes.map(Brush::bounds).chain(marks.map(|m| m.bounds));
    let all = all.chain(points);
    let models = map.models.iter().filter(|m| is_on(m.line, lines));
    let all = all.chain(volumes).chain(models.map(PlacedModel::bounds));
    let sprites = map.sprites.iter().filter(|s| is_on(s.line, lines));
    let on_surfaces = map.marks.iter().filter(|m| is_on(m.line, lines));
    let all = all.chain(sprites.map(Sprite::bounds));
    let all = all.chain(on_surfaces.map(Mark::bounds));
    all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// The lines of everything that can be in a group.
pub fn members(map: &Map) -> HashSet<usize> {
    let shapes = brushes(map).map(|brush| brush.line);
    let volumes = map.volumes.iter().map(|volume| volume.line);
    let lights = map.lights.iter().map(|light| light.line);
    let spawns = map.spawns.iter().map(|spawn| spawn.line);
    let entities = map.entities.iter().map(|entity| entity.line);
    let models = map.models.iter().map(|model| model.line);
    let paths = map.paths.iter().map(|path| path.line);
    let sprites = map.sprites.iter().map(|sprite| sprite.line);
    let marks = map.marks.iter().map(|mark| mark.line);
    let all = shapes.chain(models).chain(volumes).chain(lights);
    let all = all.chain(sprites).chain(marks);
    let all = all.chain(spawns).chain(paths).chain(entities);
    all.flatten().collect()
}

fn is_on(line: Option<usize>, lines: &BTreeSet<usize>) -> bool {
    line.is_some_and(|line| lines.contains(&line))
}

fn numbered(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().map(|(i, line)| (i + 1, line))
}

fn is_empty(line: &str) -> bool {
    without_comment(line).trim().is_empty()
}

fn not_a_member(line: usize) -> MapError {
    let message = "this line can't be in a group";
    let fix = "use only shapes, models, water, ladders, forces, lights, sprites, marks, player \
               starts, paths and entities";
    mistake(Some(line), message, Some(fix))
}

fn mistake(line: Option<usize>, message: &str, fix: Option<&str>) -> MapError {
    MapError {
        line,
        message: message.into(),
        fix: fix.map(String::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::EntityType;

    const MAP: &str = "isotope-map 1\nspawn at 9 9 0\nbox min 0 0 -1 max 20 20 0 texture a\n\
        entity door name hall-1 # moves\n\
        box min 10 10 0.1 max 11 12 2 texture a entity \"hall-1\" # left\n\
        entity trigger  name start  target \"hall-1 far  start\"  min \"8 10 0.1\"  max \"9 11 1\"\n\
        entity stop  next start\nlight toward 10 10 0.1 at 10 10 3 radius 4\n\
        entity door name far\nambient 1 2 3\n";

    fn types() -> EntityTypes {
        let mut types = EntityTypes::default();
        for new in [
            EntityType::new("trigger", "").links("target", ""),
            EntityType::new("stop", "").property("next", Value::Entity(None), ""),
            EntityType::new("train", "")
                .property("path", "", "")
                .means(Meaning::Path),
            EntityType::new("halt", "")
                .property("path", "", "")
                .means(Meaning::Path)
                .property("at", Vec3::ZERO, ""),
        ] {
            types.register(new).unwrap();
        }
        types
    }

    fn map(text: &str) -> Map {
        map_text::parse(text.as_bytes()).unwrap()
    }

    fn save(lines: &[usize]) -> Result<String, MapError> {
        Group::save(lines, &map(MAP), MAP, map_text::FORMAT, &types())
    }

    fn read(file: &str) -> Result<Group, MapError> {
        Group::read(file.as_bytes(), map_text::FORMAT)
    }

    /// Without the entity, which comes along.
    const LINES: [usize; 4] = [5, 6, 7, 8];
    /// Around the middle, 9.5 11, and on the ground.
    const FILE: &str = "isotope-group 1\nentity door name hall-1 # moves\n\
        box min 0.5 -1 0 max 1.5 1 1.9 texture a entity \"hall-1\" # left\n\
        entity trigger  name start  target \"hall-1 far  start\"  min \"-1.5 -1 0\"  max \"-0.5 0 0.9\"\n\
        entity stop  next start\nlight toward 0.5 -1 0 at 0.5 -1 2.9 radius 4\n";

    #[test]
    fn a_group_is_around_its_middle() {
        assert_eq!(save(&LINES).unwrap(), FILE);
        for (line, why) in [(1, "header"), (10, "ambient"), (0, "none"), (99, "none")] {
            assert_eq!(save(&[5, line]).unwrap_err().line, Some(line), "{why}");
        }
    }

    #[test]
    fn water_ladders_and_forces_can_be_in_a_group() {
        let text = "isotope-map 1\nspawn at 9 9 0\n\
            water min 0 0 -2 max 4 4 0 current 1 0 0 texture a # deep\n\
            ladder min 1 3.5 -2 max 2 4 1 facing 90\n\
            force min 0 0 0 max 4 1 2 push 0 5 0\n";
        let file = Group::save(&[3, 4, 5], &map(text), text, map_text::FORMAT, &types()).unwrap();
        let expected = "isotope-group 1\nwater min -2 -2 0 max 2 2 2 current 1 0 0 texture a # deep\n\
            ladder min -1 1.5 0 max 0 2 3 facing 90\n\
            force min -2 -2 2 max 2 -1 4 push 0 5 0\n";
        assert_eq!(file, expected);
        let group = read(&file).unwrap();
        let placed = group.placed(Vec3::new(2.0, 2.0, -2.0), &map(text), &types());
        assert_eq!(placed, text.lines().skip(2).collect::<Vec<_>>());
    }

    #[test]
    fn what_moves_and_switches_a_force_goes_with_it() {
        let text = "isotope-map 1\nspawn at 9 9 0\n\
            entity door name fan\nentity flow name tap\nbox min 0 0 0 max 2 2 1 texture a entity fan\n\
            force min 0 0 1 max 2 2 3 push 0 0 5 entity fan switch tap\n\
            water min 0 0 -2 max 2 2 0 texture a switch tap # wet\n";
        let save =
            |lines: &[usize]| Group::save(lines, &map(text), text, map_text::FORMAT, &types());
        // Water brings what switches it. A force has to come with a shape that takes it along.
        assert_eq!(save(&[7]).unwrap().lines().count(), 3);
        assert!(save(&[6]).unwrap_err().message.contains("no shapes"));
        let placed = read(&save(&[5, 6, 7]).unwrap()).unwrap();
        let placed = placed.placed(Vec3::X, &map(text), &types()).join("\n");
        for expected in [
            "entity door name fan-2",
            "entity flow name tap-2",
            "push 0 0 5 entity fan-2 switch tap-2",
            "texture a switch tap-2 # wet",
        ] {
            assert!(placed.contains(expected), "{placed}");
        }
        map(&format!("{text}{placed}"));
    }

    #[test]
    fn paths_can_be_in_a_group() {
        let text = "isotope-map 1\nspawn at 9 9 0\n\
            path at at 0 0 1 at 8 0 1 radius 2 at 8 4 1 # rails\n\
            path loop-1 closed at 0 0 1 at 8 0 1 at 8 4 1\nentity at name at\n";
        let file = Group::save(&[3, 4, 5], &map(text), text, map_text::FORMAT, &types()).unwrap();
        let expected = "isotope-group 1\n\
            path at at -4 -2 0 at 4 -2 0 radius 2 at 4 2 0 # rails\n\
            path loop-1 closed at -4 -2 0 at 4 -2 0 at 4 2 0\nentity at name at\n";
        assert_eq!(file, expected);
        let group = read(&file).unwrap();
        let at = Vec3::new(4.0, 2.0, 1.0);
        let placed = group.placed(at, &map(text), &types());
        let expected = [
            "path at-2 at 0 0 1 at 8 0 1 radius 2 at 8 4 1 # rails",
            "path loop-2 closed at 0 0 1 at 8 0 1 at 8 4 1",
            "entity at name at-2",
        ];
        assert_eq!(placed, expected);
        // An entity can have the name of a path.
        let other = map("isotope-map 1\nspawn at 0 0 0\nentity a name loop-1");
        let placed = group.placed(at, &other, &types());
        assert_eq!(placed, text.lines().skip(2).collect::<Vec<_>>());

        let long = format!("path {} at 0 0 0 at 1 0 0\n", "n".repeat(64));
        let into = map(&format!("isotope-map 1\nspawn at 0 0 0\n{long}"));
        let group = read(&format!("isotope-group 1\n{long}")).unwrap();
        let placed = group.placed(Vec3::ZERO, &into, &types());
        map(&format!(
            "isotope-map 1\nspawn at 0 0 0\n{long}{}",
            placed[0]
        ));
    }

    #[test]
    fn what_follows_a_path_brings_it_and_goes_with_it() {
        let text = "isotope-map 1\nspawn at 9 9 0\n\
            sweep rails min -1 0 max 1 0.2 texture at on +z a entity tram # road\n\
            repeat rails every 2 min 0 0 0 max 1 1 1 texture a\n\
            repeat-model rails model at every 2 at 0 2 0\n\
            path rails at -4 0 0 at 4 0 0\nentity door name tram\n";
        let file = Group::save(&[3, 4, 5], &map(text), text, map_text::FORMAT, &types()).unwrap();
        // Only the path has a place.
        let expected = text.replace("-4 0 0 at 4 0 0", "-4.5 -0.5 0 at 3.5 -0.5 0");
        assert!(file.lines().skip(1).eq(expected.lines().skip(2)), "{file}");
        let placed = read(&file).unwrap().placed(Vec3::X, &map(text), &types());
        let expected = [
            "sweep rails-2 min -1 0 max 1 0.2 texture at on +z a entity tram-2 # road",
            "repeat rails-2 every 2 min 0 0 0 max 1 1 1 texture a",
            "repeat-model rails-2 model at every 2 at 0 2 0",
            "path rails-2 at -3.5 -0.5 0 at 4.5 -0.5 0",
            "entity door name tram-2",
        ];
        assert_eq!(placed, expected);
        map(&format!("{text}{}", placed.join("\n")));

        let copied = crate::alter::copied(
            &BTreeSet::from([4]),
            (&map(text), text),
            Vec3::X,
            1,
            &types(),
        );
        assert_eq!(
            copied.unwrap(),
            [expected[1], "path rails-2 at -3 0 0 at 5 0 0"]
        );
    }

    #[test]
    fn a_train_brings_its_path_into_a_group_and_shares_it_with_a_copy() {
        let text = "isotope-map 1\nspawn at 9 9 0\n\
            path rails at -4 0 0 at 4 0 0\npath other at 0 9 0 at 1 9 0\n\
            entity train name rails path rails\nbox min -1 -1 0 max 1 1 1 texture a entity rails\n\
            entity halt path rails at \"2 0 0\"\nentity halt path gone\n";
        let save = |lines: &[usize]| {
            Group::save(lines, &map(text), text, map_text::FORMAT, &types()).unwrap()
        };
        let file = save(&[6, 7, 8]);
        assert_eq!(file.lines().count(), 6, "{file}");
        let placed = read(&file).unwrap();
        let placed = placed.placed(Vec3::X, &map(text), &types());
        let expected = [
            "path rails-2 at -3 0 0 at 5 0 0",
            "entity train name rails-2 path rails-2",
            "box min 0 -1 0 max 2 1 1 texture a entity rails-2",
            "entity halt path rails-2 at \"3 0 0\"",
            "entity halt path gone",
        ];
        assert_eq!(placed, expected);

        let copied = |lines: &[usize]| {
            let lines = BTreeSet::from_iter(lines.iter().copied());
            crate::alter::copied(&lines, (&map(text), text), Vec3::X, 1, &types()).unwrap()
        };
        assert_eq!(
            copied(&[5, 6, 7])[0],
            "entity train name rails-2 path rails"
        );
        assert_eq!(copied(&[3, 5])[1], "entity train name rails-2 path rails-2");

        // A new path doesn't get the name that someone is still looking for.
        let text = "isotope-map 1\nspawn at 9 9 0\npath a at 0 0 0 at 4 0 0\n\
            entity halt path a-2\n";
        let map = map(text);
        let lines = BTreeSet::from([3, 4]);
        let new = crate::alter::copied(&lines, (&map, text), Vec3::X, 1, &types()).unwrap();
        assert_eq!(new, ["path a-3 at 1 0 0 at 5 0 0", "entity halt path a-2"]);
    }

    #[test]
    fn models_can_be_in_a_group() {
        let text = "isotope-map 1\nspawn at 9 9 0\nentity door name \"big hall\"\n\
            model at at 2 2 1 turn 90 solid none entity \"big hall\" # leaf\n\
            model a/b scale 2 at 4 2 1\n";
        let file = Group::save(&[4, 5], &map(text), text, map_text::FORMAT, &types()).unwrap();
        let expected = "isotope-group 1\nentity door name \"big hall\"\n\
            model at at -1 0 0 turn 90 solid none entity \"big hall\" # leaf\n\
            model a/b scale 2 at 1 0 0\n";
        assert_eq!(file, expected);
        let placed = read(&file)
            .unwrap()
            .placed(Vec3::new(5.0, 0.0, 0.5), &map(text), &types());
        let expected = [
            "entity door name \"big hall-2\"",
            "model at at 4 0 0.5 turn 90 solid none entity \"big hall-2\" # leaf",
            "model a/b scale 2 at 6 0 0.5",
        ];
        assert_eq!(placed, expected);
        let both = map(&(text.to_owned() + &placed.join("\n")));
        assert_eq!(both.models[2].mover, Some(1));
    }

    #[test]
    fn sprites_and_marks_can_be_in_a_group() {
        let text = "isotope-map 1\nspawn at 9 9 0\nentity door name hall\n\
            box min 2 2 1 max 4 3 3 texture a entity hall\n\
            mark at at 3 2 2 facing 0 -1 0 size 0.5 entity hall # sign\n\
            sprite glow at 3 2 4 size 1 height 2\nmark stain at 3 1 1 facing 0 0 1 size 2\n";
        // The mark brings its door, but not the box.
        let save =
            |lines: &[usize]| Group::save(lines, &map(text), text, map_text::FORMAT, &types());
        assert!(save(&[5]).unwrap().contains("entity door name hall\n"));
        let file = save(&[4, 5, 6, 7]).unwrap();
        // From 2 0 1 to 4 3 5: the stain reaches furthest to the south, and the glow up.
        let expected = "isotope-group 1\nentity door name hall\n\
            box min -1 0.5 0 max 1 1.5 2 texture a entity hall\n\
            mark at at 0 0.5 1 facing 0 -1 0 size 0.5 entity hall # sign\n\
            sprite glow at 0 0.5 3 size 1 height 2\nmark stain at 0 -0.5 0 facing 0 0 1 size 2\n";
        assert_eq!(file, expected);
        let placed = read(&file).unwrap();
        let placed = placed.placed(Vec3::new(3.0, 1.5, 2.0), &map(text), &types());
        let expected = [
            "entity door name hall-2",
            "box min 2 2 2 max 4 3 4 texture a entity hall-2",
            "mark at at 3 2 3 facing 0 -1 0 size 0.5 entity hall-2 # sign",
            "sprite glow at 3 2 5 size 1 height 2",
            "mark stain at 3 1 2 facing 0 0 1 size 2",
        ];
        assert_eq!(placed, expected);
        let both = map(&(text.to_owned() + &placed.join("\n")));
        assert_eq!(both.marks[2].mover, Some(1));
        let lines = BTreeSet::from([6]);
        let size = bounds(&map(text), &lines).map(|(min, max)| max - min);
        assert_eq!(size, Some(Vec3::new(1.0, 1.0, 2.0)));
    }

    #[test]
    fn a_light_brings_its_entity_and_follows_its_name() {
        let text = "isotope-map 1\nspawn at 9 9 0\nentity lamp name hall\n\
            light at 1 1 2 radius 4 entity hall # old\n";
        let file = Group::save(&[4], &map(text), text, map_text::FORMAT, &types()).unwrap();
        assert!(file.contains("entity lamp name hall\n"), "{file}");
        let placed = read(&file).unwrap();
        let placed = placed.placed(Vec3::X, &map(text), &types());
        assert_eq!(placed[0], "entity lamp name hall-2");
        assert!(placed[1].contains("entity hall-2"), "{placed:?}");
        let both = map(&(text.to_owned() + &placed.join("\n")));
        assert_eq!(both.lights[1].entity, Some(1));
    }

    #[test]
    fn a_placed_group_has_names_that_are_free() {
        let group = read(FILE).unwrap();
        let at = Vec3::new(1.0, 1.0, 0.0);
        let placed = |into: &str| group.placed(at, &map(into), &types());
        let first = [
            "entity door name hall-1 # moves",
            "box min 1.5 0 0 max 2.5 2 1.9 texture a entity \"hall-1\" # left",
            "entity trigger  name start  target \"hall-1 far  start\"  min \"-0.5 0 0\"  max \"0.5 1 0.9\"",
            "entity stop  next start",
            "light toward 1.5 0 0 at 1.5 0 2.9 radius 4",
        ];
        let empty = "isotope-map 1\nspawn at 0 0 0";
        assert_eq!(placed(empty), first);
        // Other entities have both names, and one more. Only links inside follow.
        let more = MAP.to_owned() + "entity a name hall-2\n";
        let second = [
            "entity door name hall-3 # moves",
            "box min 1.5 0 0 max 2.5 2 1.9 texture a entity hall-3 # left",
            "entity trigger  name start-2  target \"hall-3 far start-2\"  min \"-0.5 0 0\"  max \"0.5 1 0.9\"",
            "entity stop  next start-2",
            first[4],
        ];
        assert_eq!(placed(&more), second);
        map(&(more + &second.join("\n")));
    }

    #[test]
    fn a_new_name_is_not_what_a_link_to_the_outside_says() {
        let file = "isotope-group 1\nentity door name hall\n\
            entity trigger target \"hall hall-2\"\nentity stop next hall-3";
        let into = map("isotope-map 1\nspawn at 0 0 0\nentity a name hall");
        let placed = read(file).unwrap().placed(Vec3::ZERO, &into, &types());
        let expected = [
            "entity door name hall-4",
            "entity trigger target \"hall-4 hall-2\"",
            "entity stop next hall-3",
        ];
        assert_eq!(placed, expected);
    }

    #[test]
    fn a_wrong_file_is_refused_with_its_line() {
        for (file, line, message) in [
            ("", None, "empty"),
            ("# nothing\n\n", None, "empty"),
            ("\nisotope-map 1", Some(2), "first line"),
            ("isotope-group 2", Some(1), "first line"),
            ("isotope-group 1\n\n# x", None, "nothing"),
            ("isotope-group 1\nbax", Some(2), "unknown"),
            ("isotope-group 1\n\nsky top 1 2 3", Some(3), "can't be"),
            (
                "isotope-group 1\nbox min 0 0 0 max 1 1 1 texture a entity b",
                Some(2),
                "no entity",
            ),
        ] {
            let error = read(file).err().expect(file);
            assert_eq!(error.line, line, "{file}");
            assert!(error.message.contains(message), "{}", error.message);
        }
        let large = FILE.to_owned() + &" ".repeat(MAX_GROUP_BYTES);
        assert!(read(&large).is_err());
        read("# a lamp\nisotope-group  1 # x\r\nlight at 0 0 0 radius 1\r\n").unwrap();
    }

    #[test]
    fn many_equal_names_take_no_time() {
        let many: String = (1..=8000)
            .map(|i| format!("entity a name b-{i}\n"))
            .collect();
        let group = read(&format!("isotope-group 1\n{many}")).unwrap();
        let into = map(&format!("isotope-map 1\nspawn at 0 0 0\n{many}"));
        let start = std::time::Instant::now();
        let placed = group.placed(Vec3::ZERO, &into, &types());
        assert_eq!(placed[7999], "entity a name b-16000");
        assert!(start.elapsed().as_secs() < 10);
    }
}
