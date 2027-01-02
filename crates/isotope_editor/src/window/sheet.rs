// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the panel Properties says about some lines of a map: which values they have, and
//! what those are now. It knows no single statement, so it also shows new ones. Only
//! lights have rows of their own, in `light.rs`.

use super::light;
use super::links::Known;
use super::marks::{color, color_of_light};
use super::path_rows::{self, POINTS};
use super::views::ENTITY;
use super::{entity_on, title};
use editor_api::fields::{KEPT, Row};
use editor_api::{Icon, Kind, icon_of};
use map_api::{Entity, Map, Plays};
use map_text::{Group, Setting, kind, read_value, sides, statement, with_side, with_value};
use std::rc::Rc;
use ui_egui::egui::Color32;
use world::{Allows, Choice, EntityType, Error, Meaning, Property, Role, Value};

/// The titles of the groups, in their order. The first one needs none.
pub const GROUPS: [&str; 8] = [
    "", "Place", POINTS, "Shape", "Look", "Links", "Behavior", SIDES,
];
pub const SIDES: &str = "Sides";
/// What people call a statement, and its icon. Others have the icon with their own name, or
/// that of a box.
const CALLED: [(&str, &str, Icon); 5] = [
    ("spawn", "player start", Icon::User),
    ("sky", "sky", Icon::Cloud),
    ("ambient", "ambient light", Icon::SunDim),
    ("model", "model", Icon::Package),
    ("force", "force", Icon::Zap),
];
/// Of a heading for several things.
const MAX_KINDS: usize = 4;

/// One value of everything that is selected.
#[derive(Clone)]
pub struct Cell {
    pub property: Property,
    pub value: Option<String>,
    pub is_mixed: bool,
    pub is_required: bool,
    /// What happens without it, if that isn't the default.
    pub automatic: Option<String>,
    pub group: &'static str,
    pub problem: Option<String>,
    pub names: Rc<[String]>,
}

impl Cell {
    pub fn new(property: Property, group: &'static str) -> Self {
        Self {
            property,
            value: None,
            is_mixed: false,
            is_required: false,
            automatic: None,
            group,
            problem: None,
            names: Rc::new([]),
        }
    }

    pub fn row(&self) -> Row<'_> {
        Row {
            is_mixed: self.is_mixed,
            is_required: self.is_required,
            problem: self.problem.clone(),
            names: self.names.iter().map(String::as_str).collect(),
            automatic: self.automatic.as_deref(),
            ..Row::new(&self.property, self.value.as_deref())
        }
    }

    /// What the map has to say for this value. None if that is the default.
    pub fn text(&self, text: &str) -> Result<Option<String>, String> {
        let property = &self.property;
        let is_default = match property.default {
            // The list has only names that exist.
            Value::Entity(_) => text.is_empty(),
            // A name can have `KEPT` in it.
            Value::Text(_) => property.value(text).map_err(|e| e.to_string())? == property.default,
            _ => {
                let whole = property.value(&text.replace(KEPT, "0"));
                whole.map_err(|e| e.to_string())? == property.default && !text.contains(KEPT)
            }
        };
        let can_leave_out = !self.is_required && self.automatic.is_none();
        Ok((!(is_default && can_leave_out)).then(|| text.into()))
    }

    /// What counts in a line, also if the line doesn't say it.
    fn counts(&self) -> Option<String> {
        if self.value.is_some() || self.automatic.is_some() {
            return self.value.clone();
        }
        Some(self.property.default.written())
    }

    /// Of a vector, the numbers that both have, and `KEPT` for the others.
    fn numbers_in_common(&self, other: &Self) -> Option<String> {
        let is_vector = matches!(self.property.default, Value::Vector(_));
        let [a, b] = [self, other].map(|cell| match cell.is_mixed {
            true => cell.value.clone(),
            false => cell.counts(),
        });
        let (a, b) = a.zip(b).filter(|_| is_vector)?;
        let words = a.split_whitespace().zip(b.split_whitespace());
        let words: Vec<&str> = words.map(|(a, b)| if a == b { a } else { KEPT }).collect();
        let has_some = words.iter().any(|word| *word != KEPT);
        has_some.then(|| words.join(" "))
    }

    /// Whether one control fits both.
    fn is_like(&self, other: &Self) -> bool {
        let [a, b] = [&self.property, &other.property];
        a.name == b.name
            && a.default.kind() == b.default.kind()
            && (a.role, &a.allows.choices) == (b.role, &b.allows.choices)
            && a.allows.meaning == b.allows.meaning
    }
}

/// What is above the rows.
#[derive(Clone)]
pub struct Heading {
    pub icon: Icon,
    /// None for that of the text.
    pub color: Option<Color32>,
    /// What it is, such as its type.
    pub title: String,
    pub name: String,
    /// Such as its line.
    pub note: String,
    pub hint: String,
}

impl Heading {
    /// In a message.
    pub fn called(&self) -> String {
        let Self {
            title, name, note, ..
        } = self;
        match (name.as_str(), note.as_str()) {
            (_, "") => title.clone(),
            ("", note) => format!("{title} in {note}"),
            (name, _) => format!("{title} {name}"),
        }
    }
}

pub struct Unknown {
    pub property: Property,
    pub value: String,
    /// None if nobody knows the type either.
    pub problem: Option<String>,
}

pub struct Sheet {
    pub heading: Heading,
    pub cells: Vec<Cell>,
    /// What an entity says that its type doesn't have.
    pub unknown: Vec<Unknown>,
    /// The entity that a shape belongs to.
    pub owner: Option<(usize, String)>,
    pub warning: Option<&'static str>,
}

/// Where the lines are.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub map: &'a Map,
    /// Its file.
    pub text: &'a str,
    pub known: &'a Known,
    /// The chosen point of a path, from 0.
    pub point: Option<usize>,
}

impl Source<'_> {
    fn entity(&self, line: usize) -> Option<&Entity> {
        let mut entities = self.map.entities.iter();
        entities.find(|entity| entity.line == Some(line))
    }
}

impl Sheet {
    pub fn cell(&self, name: &str) -> Option<&Cell> {
        self.cells.iter().find(|cell| cell.property.name == name)
    }

    /// None if none of the lines has a value.
    pub fn new(source: &Source, lines: &[usize]) -> Option<Self> {
        let all: Vec<&str> = source.text.lines().collect();
        let text = |line: &usize| Some((*line, *all.get(line.checked_sub(1)?)?));
        let is_known = |(_, text): &(usize, &str)| {
            kind(text).is_some_and(|kind| kind == "entity" || statement(kind).is_some())
        };
        let found: Vec<(usize, &str)> = lines.iter().filter_map(text).filter(is_known).collect();
        let names = Names::new(source);
        let mut sheets = found.iter().map(|at| Self::of_line(source, *at, &names));
        let mut sheet = sheets.next()?;
        if found.len() == 1 {
            return Some(sheet);
        }
        let mut kinds = vec![(sheet.heading.clone(), 1)];
        for other in sheets {
            sheet.keep_common(&other);
            let same = |(heading, _): &&mut (Heading, usize)| heading.title == other.heading.title;
            match kinds.iter_mut().find(same) {
                Some((_, count)) => *count += 1,
                None => kinds.push((other.heading, 1)),
            }
        }
        let first = &kinds[0].0;
        let is_one_kind = kinds.len() == 1;
        let (icon, color) = match is_one_kind {
            true => (first.icon, first.color),
            false => (Icon::List, None),
        };
        let mut names = kinds.iter().take(MAX_KINDS).map(|(heading, count)| {
            let title = &heading.title;
            if *count == 1 {
                title.clone()
            } else {
                format!("{count} x {title}")
            }
        });
        let mut name: String = names.by_ref().collect::<Vec<_>>().join(", ");
        if kinds.len() > MAX_KINDS {
            name += " and others";
        }
        sheet.heading = Heading {
            icon,
            color,
            title: format!("{} things selected", found.len()),
            hint: format!(
                "{name}.\nThe rows are the values that all of them have. A change goes to all of \
                 them, in one step to undo."
            ),
            name,
            note: String::new(),
        };
        sheet.unknown.clear();
        sheet.cells.iter_mut().for_each(|cell| cell.problem = None);
        sheet.warning = None;
        Some(sheet)
    }

    /// Leaves only the rows that the other one has too.
    fn keep_common(&mut self, other: &Self) {
        self.owner
            .take_if(|owner| Some(&*owner) != other.owner.as_ref());
        self.cells.retain_mut(|cell| {
            let mut others = other.cells.iter();
            let Some(other) = others.find(|other| other.is_like(cell)) else {
                return false;
            };
            cell.is_required |= other.is_required;
            if cell.is_mixed || cell.counts() != other.counts() {
                cell.value = cell.numbers_in_common(other);
                cell.is_mixed = true;
            } else if cell.value.is_none() {
                cell.value.clone_from(&other.value);
            }
            true
        });
    }

    fn of_line(source: &Source, (line, text): (usize, &str), names: &Names) -> Self {
        match source.entity(line) {
            Some(entity) => Self::of_entity(source, (line, text), entity, names),
            None => Self::of_statement(source, (line, text), names),
        }
    }

    fn of_entity(
        source: &Source,
        (line, text): (usize, &str),
        entity: &Entity,
        names: &Names,
    ) -> Self {
        let known = source.known.types.get(&entity.type_name);
        let cells = settings(known).into_iter().map(|property| {
            let value = read_value(text, &property.name);
            let problem = value
                .as_ref()
                .and_then(|text| names.problem(&property, text));
            let names = match (&property.default, property.role) {
                (_, Role::Links) => names.activatable.clone(),
                (Value::Entity(_), _) => names.all.clone(),
                _ if names_path(&property) => names.paths.clone(),
                _ => Rc::new([]),
            };
            Cell {
                value,
                problem,
                names,
                ..Cell::new(property.clone(), group_of(&property))
            }
        });
        let cells: Vec<Cell> = cells.collect();
        let is_known = |name: &str| cells.iter().any(|cell| cell.property.name == name);
        let unknown = entity.properties.iter().filter(|(name, _)| !is_known(name));
        let unknown = unknown.map(|(name, value)| {
            let mistake = known.map(|_| {
                let error = Error::UnknownProperty {
                    type_name: entity.type_name.clone(),
                    property: name.clone(),
                };
                error.to_string()
            });
            Unknown {
                property: text_property(name, ""),
                value: value.clone(),
                problem: mistake,
            }
        });
        let unknown = unknown.collect();
        let name = read_value(text, "name").unwrap_or_default();
        let hint = known.map_or("", EntityType::description);
        Self {
            heading: Heading {
                icon: icon_of(known),
                color: Some(ENTITY),
                title: entity.type_name.clone(),
                name,
                note: format!("line {line}"),
                hint: hint.into(),
            },
            cells,
            unknown,
            owner: None,
            warning: (known.is_none()).then_some("The game doesn't know this type."),
        }
    }

    fn of_statement(source: &Source, (line, text): (usize, &str), names: &Names) -> Self {
        let kind = kind(text).unwrap_or_default();
        let known = statement(kind);
        let settings = known.map_or(&[][..], |known| &known.values);
        let cells = settings.iter().map(|setting| Cell {
            is_required: setting.is_required,
            // It is no text to copy, so the names in it need no quotes.
            automatic: setting.automatic.map(|what| what.replace('`', "")),
            value: read_value(text, &setting.property.name),
            names: match names_path(&setting.property) {
                true => names.paths.clone(),
                false => Rc::new([]),
            },
            ..Cell::new(setting.property.clone(), title_of(setting.group))
        });
        let mut cells: Vec<Cell> = light::rows(text, cells.collect());
        let is_name = |cell: &&mut Cell| ["entity", "switch"].contains(&&*cell.property.name);
        for cell in cells.iter_mut().filter(is_name) {
            // It is one of a few names, so nobody has to write it.
            cell.property.default = Value::Entity(None);
            cell.names = match (kind, &*cell.property.name) {
                ("light", _) | (_, "switch") => names.all.clone(),
                _ => names.with_shapes.clone(),
            };
        }
        if let Some(cell) = cells
            .iter_mut()
            .find(|cell| cell.property.name == "animation")
        {
            cell.property.allows.choices = animations(source.map, line, cell.value.as_deref());
        }
        cells.extend(cells_of_sides(text, settings));
        let is_path = kind == "path";
        if is_path {
            // Its name and whether it is closed come before its points.
            cells.iter_mut().for_each(|cell| cell.group = GROUPS[0]);
            cells.extend(path_rows::rows(text, source.point));
        }
        let called = CALLED.iter().find(|(name, ..)| *name == kind);
        let own = || (kind, Icon::from_name(kind).unwrap_or(Icon::Box));
        let (mut title, mut icon) = called.map_or_else(own, |(_, title, icon)| (*title, *icon));
        let color = match kind {
            "light" | "sun" | "sky" | "ambient" => {
                let light = source.map.lights.iter().find(|l| l.line == Some(line));
                Some(light.map_or(color(Kind::Sun), |light| color_of_light(light.color)))
            }
            "spawn" => Some(color(Kind::PlayerStart)),
            "ladder" => Some(color(Kind::Ladder)),
            "force" => Some(color(Kind::Force)),
            "path" => Some(color(Kind::Path)),
            _ => None,
        };
        if kind == "light" && read_value(text, "toward").is_some() {
            (title, icon) = ("spotlight", Icon::Spotlight);
        }
        let entities = &source.map.entities;
        let owner = entity_on(source.map, line).map(|i| (i, self::title(&entities[i])));
        Self {
            heading: Heading {
                icon,
                color,
                title: title.into(),
                name: match is_path {
                    true => read_value(text, "path").unwrap_or_default(),
                    false => String::new(),
                },
                note: match path_rows::length(source.map, line) {
                    Some(length) => format!("{length}, line {line}"),
                    None => format!("line {line}"),
                },
                hint: known.map_or("", |known| known.description).into(),
            },
            cells,
            unknown: Vec::new(),
            owner,
            warning: None,
        }
    }
}

/// What the model of a line can play. Empty if nobody knows, and then people write a name.
fn animations(map: &Map, line: usize, now: Option<&str>) -> Vec<Choice> {
    let mut models = map.models.iter();
    let model = models.find(|model| model.line == Some(line));
    let Some(model) = model.filter(|model| model.shape.is_some()) else {
        return Vec::new();
    };
    let choice = |name: &str, description: &str| Choice {
        name: name.into(),
        description: description.into(),
    };
    let mut choices = vec![choice(Plays::NOTHING, "It stands still.")];
    let names = model
        .animations
        .iter()
        .filter(|name| *name != Plays::NOTHING);
    choices.extend(names.map(|name| choice(name, "It plays this again and again.")));
    if let Some(now) = now.filter(|now| choices.iter().all(|choice| choice.name != *now)) {
        choices.push(choice(now, "The model doesn't have this."));
    }
    choices
}

/// The names of the entities and paths that a value can mean.
struct Names {
    all: Rc<[String]>,
    /// Those that something can start.
    activatable: Rc<[String]>,
    with_shapes: Rc<[String]>,
    paths: Rc<[String]>,
}

impl Names {
    fn new(source: &Source) -> Self {
        let named = |is_wanted: &dyn Fn(&EntityType) -> bool| -> Rc<[String]> {
            let entities = source.map.entities.iter();
            let entities = entities.filter(|entity| {
                let known = source.known.types.get(&entity.type_name);
                known.is_none_or(is_wanted)
            });
            let names = entities.filter_map(|entity| {
                let mut properties = entity.properties.iter();
                let (_, name) = properties.find(|(name, _)| name == "name")?;
                (!name.is_empty()).then(|| name.clone())
            });
            let names: std::collections::BTreeSet<String> = names.collect();
            names.into_iter().collect()
        };
        Self {
            all: named(&|_| true),
            activatable: named(&EntityType::is_activatable),
            with_shapes: named(&EntityType::does_need_shapes),
            paths: source.map.paths.iter().map(|p| p.name.clone()).collect(),
        }
    }

    /// What is wrong with a value in the map.
    fn problem(&self, property: &Property, text: &str) -> Option<String> {
        let named: Vec<&str> = match (&property.default, property.role) {
            (_, Role::Links) => text.split_whitespace().collect(),
            (Value::Entity(_), _) if !text.is_empty() => vec![text],
            _ if names_path(property) => {
                let is_known = text.is_empty() || self.paths.iter().any(|path| path == text);
                let error = Error::UnknownPath {
                    property: property.name.clone(),
                    path: text.into(),
                };
                return (!is_known).then(|| error.to_string());
            }
            _ => return property.value(text).err().map(|error| error.to_string()),
        };
        let is_missing = |name: &&str| !self.all.iter().any(|other| other == name);
        let error = Error::UnknownTarget {
            property: property.name.clone(),
            target: named.into_iter().find(is_missing)?.into(),
        };
        Some(error.to_string())
    }
}

fn names_path(property: &Property) -> bool {
    property.allows.meaning == Some(Meaning::Path)
}

fn text_property(name: &str, description: &str) -> Property {
    Property {
        name: name.into(),
        description: description.into(),
        default: "".into(),
        role: Role::Setting,
        shared: false,
        allows: Allows::default(),
    }
}

/// What a map can choose for an entity of this type.
fn settings(known: Option<&EntityType>) -> Vec<Property> {
    let name = text_property(
        "name",
        "What shapes, links and scripts call it. If you change it, its shapes and links follow, but \
         not scripts.",
    );
    let own = known.map_or(&[][..], |known| known.properties());
    let own = own.iter().filter(|p| p.role != Role::State).cloned();
    std::iter::once(name).chain(own).collect()
}

fn group_of(property: &Property) -> &'static str {
    match (&property.default, property.allows.meaning) {
        _ if property.name == "name" => "",
        _ if property.role == Role::Links => "Links",
        (Value::Entity(_), _) => "Links",
        (_, Some(Meaning::Place | Meaning::Facing | Meaning::Path)) => "Place",
        (_, Some(Meaning::Material | Meaning::Color | Meaning::Model)) => "Look",
        _ => "Behavior",
    }
}

fn title_of(group: Group) -> &'static str {
    match group {
        Group::Place => "Place",
        Group::Shape => "Shape",
        Group::Look => "Look",
        Group::Behavior => "Behavior",
    }
}

/// The three values of each side that has something of its own. Their names are the side
/// and the value, such as "+x tile".
fn cells_of_sides(line: &str, settings: &[Setting]) -> Vec<Cell> {
    let mut cells = Vec::new();
    for side in sides(line) {
        let values = [
            ("texture", side.texture),
            ("tile", side.tile),
            ("shift", side.shift),
        ];
        for (what, value) in values {
            let Some(whole) = settings.iter().find(|s| s.property.name == what) else {
                continue;
            };
            let mut property = whole.property.clone();
            property.name = format!("{} {what}", side.name);
            property.description = format!("The {what} of the side {} alone.", side.name);
            cells.push(Cell {
                value,
                automatic: Some("as the whole shape".into()),
                ..Cell::new(property, SIDES)
            });
        }
    }
    cells
}

/// The side and its value, if the name of a row means one.
fn side_of<'a>(line: &str, name: &'a str) -> Option<(&'a str, &'a str)> {
    name.rsplit_once(' ')
        .filter(|_| kind(line) != Some("entity"))
}

/// What a line says for the row with this name.
pub fn read(line: &str, name: &str) -> Option<String> {
    if let Some(value) = path_rows::read(line, name) {
        return value;
    }
    if let Some((wanted, what)) = side_of(line, name) {
        let side = sides(line).into_iter().find(|side| side.name == wanted)?;
        return match what {
            "texture" => side.texture,
            "tile" => side.tile,
            _ => side.shift,
        };
    }
    light::read(line, name).unwrap_or_else(|| read_value(line, name))
}

/// Puts what a line says in place of the numbers that it keeps. `default` counts if it says
/// nothing.
pub fn filled(line: &str, name: &str, value: &str, default: &Value) -> String {
    if !matches!(default, Value::Vector(_)) || !value.contains(KEPT) {
        return value.into();
    }
    let old = read(line, name).unwrap_or_else(|| default.written());
    let words = value.split_whitespace().zip(old.split_whitespace());
    let words = words.map(|(new, old)| if new == KEPT { old } else { new });
    words.collect::<Vec<_>>().join(" ")
}

/// The line with another value in a row. None takes it out.
pub fn changed(map: &Map, line: &str, name: &str, value: Option<&str>) -> Result<String, String> {
    if let Some(new) = path_rows::with(line, name, value) {
        return new;
    }
    if let Some((side, what)) = side_of(line, name) {
        return with_side(line, side, what, value);
    }
    light::with(map, line, name, value).unwrap_or_else(|| with_value(line, name, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "isotope-map 1
spawn at 0 0 0
box min 0 0 0  max 1 1 1  texture a  tile 2  on +x b
wedge min 0 0 0  max 1 2 1  texture a  tile 2  rises +x
light at 0 0 3  radius 4
light at 1 0 3  radius 4  brightness 1  toward 0 0 0
entity door  name hall  nonsense 1
box min 5 0 0  max 6 1 1  texture a  entity hall
entity button  name bell  target \"hall gone\"
entity nobody  knows this
model yard/drum at 1 2 0  scale 2
path rails at 0 0 0 at 9 0 0
entity train  path rails
entity stop  path road
sweep rails  min 0 0  max 1 1  texture a";

    fn sheet(lines: &[usize]) -> Sheet {
        let map = map_text::parse(MAP.as_bytes()).unwrap();
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        let known = Known::new(registry.take().unwrap(), &map, &Default::default());
        let source = Source {
            map: &map,
            text: MAP,
            known: &known,
            point: None,
        };
        Sheet::new(&source, lines).unwrap()
    }

    #[test]
    fn every_value_of_every_statement_has_a_row() {
        // These show others instead, or only when they mean something.
        let hidden = ["direction", "toward", "cone"];
        for known in map_text::statements() {
            let line = known.name;
            let cells = known
                .values
                .iter()
                .map(|setting| Cell::new(setting.property.clone(), title_of(setting.group)));
            let rows = light::rows(line, cells.collect());
            for setting in &known.values {
                let name = &setting.property.name;
                let has_row = rows.iter().any(|cell| cell.property.name == *name);
                assert!(has_row || hidden.contains(&name.as_str()), "{line} {name}");
            }
            assert!(rows.iter().all(|cell| GROUPS.contains(&cell.group)));
        }
    }

    #[test]
    fn different_shapes_share_what_both_have() {
        let sheet = sheet(&[3, 4]);
        assert_eq!(sheet.heading.title, "2 things selected");
        assert_eq!(sheet.heading.name, "box, wedge");
        let value = |name: &str| {
            let cell = sheet.cell(name)?;
            Some((cell.is_mixed, cell.value.clone()?))
        };
        assert_eq!(value("tile"), Some((false, "2".into())));
        assert_eq!(value("max"), Some((true, "1 _ 1".into())));
        assert!(sheet.cell("rises").is_none() && sheet.cell("+x texture").is_none());
    }

    #[test]
    fn a_default_is_the_same_as_the_value_written_out() {
        let sheet = sheet(&[5, 6]);
        let brightness = sheet.cell("brightness").unwrap();
        assert!(!brightness.is_mixed && brightness.value.as_deref() == Some("1"));
        assert!(sheet.cell("shines").unwrap().is_mixed);
        // Only one of them is a spotlight.
        assert!(sheet.cell("toward").is_none());
    }

    #[test]
    fn entities_say_what_is_wrong_and_shapes_whose_they_are() {
        let door = sheet(&[7]);
        assert!(door.unknown.len() == 1 && door.unknown[0].problem.is_some());
        assert_eq!(sheet(&[8]).owner, Some((0, "door hall".into())));
        let bell = sheet(&[9]);
        let target = bell.cell("target").unwrap();
        assert!(target.problem.as_ref().unwrap().contains("gone"));
        let nobody = sheet(&[10]);
        assert!(nobody.warning.is_some() && nobody.unknown[0].problem.is_none());
    }

    #[test]
    fn a_light_says_what_switches_it_and_a_shape_whether_it_blocks_light() {
        let light = sheet(&[5]);
        let entity = light.cell("entity").unwrap();
        // A lamp needs no shapes, so every entity is offered.
        assert!(entity.names.contains(&"bell".to_owned()) && light.owner.is_none());
        let text = changed(
            &Map::default(),
            "light at 0 0 3  radius 4",
            "entity",
            Some("big hall"),
        );
        assert_eq!(
            text.unwrap(),
            "light at 0 0 3  radius 4  entity \"big hall\""
        );
        assert!(sheet(&[8]).cell("shadow").is_some());
        let text = changed(&Map::default(), "box min 0 0 0", "shadow", Some("true"));
        assert_eq!(text.unwrap(), "box min 0 0 0  shadow");
    }

    #[test]
    fn the_name_of_a_path_is_one_of_those_in_the_map() {
        let cell = |line: usize, name: &str| sheet(&[line]).cell(name).unwrap().clone();
        assert!(cell(13, "path").problem.is_none() && *cell(13, "path").names == ["rails"]);
        assert!(cell(14, "path").problem.unwrap().contains("road"));
        assert_eq!(*cell(15, "sweep").names, ["rails"]);
    }

    #[test]
    fn a_model_is_chosen_by_its_picture() {
        let sheet = sheet(&[11]);
        assert_eq!(sheet.heading.called(), "model in line 11");
        let model = sheet.cell("model").unwrap();
        assert_eq!(model.property.allows.meaning, Some(Meaning::Model));
        assert_eq!(model.value.as_deref(), Some("yard/drum"));
        assert!(model.group == "Look" && model.is_required);
    }

    #[test]
    fn an_animation_is_one_of_those_that_the_model_has() {
        let text = MAP.replace("2 0  scale 2", "2 0  scale 2  animation gone");
        let mut map = map_text::parse(text.as_bytes()).unwrap();
        let known = Known::new(
            modules::assemble(crate::MODULES).unwrap().take().unwrap(),
            &map,
            &Default::default(),
        );
        let cell = |map: &Map| {
            let (known, point) = (&known, None);
            let text = &text;
            let source = Source {
                map,
                text,
                known,
                point,
            };
            let sheet = Sheet::new(&source, &[11]).unwrap();
            sheet.cell("animation").unwrap().clone()
        };
        // While nobody knows what it has, people write any name.
        assert!(cell(&map).property.allows.choices.is_empty());
        map.models[0].shape = Some(std::sync::Arc::new(map_api::ModelShape {
            min: glam::Vec3::ZERO,
            max: glam::Vec3::ONE,
            opaque: Vec::new(),
        }));
        map.models[0].animations = ["Fan Action", "turn_left"].map(String::from).into();
        let cell = cell(&map);
        let names = cell.property.allows.choices.iter().map(|c| &*c.name);
        let names: Vec<&str> = names.collect();
        assert_eq!(names, ["none", "Fan Action", "turn_left", "gone"]);
        assert_eq!(cell.value.as_deref(), Some("gone"));
        assert_eq!(cell.text("turn_left"), Ok(Some("turn_left".into())));
        assert!(cell.text("other").is_err());
    }

    #[test]
    fn only_numbers_that_someone_wrote_replace_others() {
        let default = Value::Vector(world::Vec3::ZERO);
        let line = "box min 1 2 3  max 4 5 6  texture a";
        assert_eq!(filled(line, "min", "_ 7 _", &default), "1 7 3");
        assert_eq!(filled("light", "at", "_ 7 _", &default), "0 7 0");
        assert_eq!(filled("entity a name _", "name", "_", &"".into()), "_");
    }
}
