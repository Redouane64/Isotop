// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lights: the rows of Properties that say more than the numbers in the map, such as where
//! the sun stands, and the light of the world, which people add and remove. While someone
//! changes a light, the 3D view shows it already.

use super::follow::Work;
use super::sheet::Cell;
use super::*;
use map_api::MAX_COORDINATE;
use map_text::{kind, option, with_option};
use world::{Allows, Choice, Property, Role, Value};

pub const SUN: &str = "sun";
const ENTITY: &str = "entity";
/// Those that have no place in the map: the statement, its name, what adds it, and the
/// line for that.
pub const WORLD: [(&str, &str, &str, &str); 3] = [
    (
        SUN,
        "Sun",
        "Add a sun",
        "sun direction -0.5 0.55 -0.75  color 255 226 180  brightness 2.6",
    ),
    (
        "sky",
        "Sky",
        "Add light from the sky",
        "sky color 150 180 225  brightness 1.6",
    ),
    (
        "ambient",
        "Ambient light",
        "Add ambient light",
        "ambient 24 26 32",
    ),
];

/// Below a lamp without a floor.
const SPOT_LENGTH: f32 = 3.0;
const FAR: f64 = MAX_COORDINATE as f64;
/// What the rows of their own are called.
const COMPASS: &str = "compass";
const HEIGHT: &str = "height";
const SHINES: &str = "shines";
const EVERYWHERE: &str = "all directions";
const SPOTLIGHT: &str = "spotlight";
/// Clockwise from the north, as on a compass.
const WAYS: [&str; 8] = [
    "north",
    "north-east",
    "east",
    "south-east",
    "south",
    "south-west",
    "west",
    "north-west",
];

#[derive(Default)]
pub struct Lights {
    /// The statement of the one that is selected in the list of entities.
    pub world: Option<&'static str>,
    /// The line of a lamp that someone drags, and what it will say.
    pub dragged: Option<(usize, String)>,
    changes: Vec<Change>,
    /// The lines that the 3D view shows, which the file doesn't have yet.
    tried: Vec<(usize, String)>,
}

enum Change {
    Add {
        kind: &'static str,
        text: &'static str,
    },
    Remove {
        line: usize,
        text: String,
    },
}

fn numbers(line: &str, name: &str) -> Option<[f64; 3]> {
    let words = option(line, name)?;
    let number = |i: usize| words.get(i)?.parse().ok();
    Some([number(0)?, number(1)?, number(2)?])
}

fn written(numbers: [f64; 3]) -> String {
    // Without the difference between 0 and -0.
    numbers.map(|n| (n + 0.0).to_string()).join(" ")
}

fn is_spotlight(line: &str) -> bool {
    option(line, "toward").is_some()
}

/// The rows of a line, from those that every statement has.
pub fn rows(line: &str, mut cells: Vec<Cell>) -> Vec<Cell> {
    let at = |cells: &[Cell], name: &str| cells.iter().position(|c| c.property.name == name);
    match kind(line) {
        Some(SUN) => {
            if let Some(i) = at(&cells, "direction") {
                let group = cells[i].group;
                let own = [compass(line), height()].map(|property| Cell {
                    value: read(line, &property.name).flatten(),
                    is_required: true,
                    ..Cell::new(property, group)
                });
                cells.splice(i..=i, own);
            }
        }
        Some("sky") => {
            for cell in &mut cells {
                // Without a color of its own, it has about that of the light.
                if ["top", "horizon"].contains(&cell.property.name.as_str())
                    && let Some(color) = numbers(line, "color")
                {
                    cell.property.default = Vec3::from_array(color.map(|n| n as f32)).into();
                }
            }
        }
        Some("light") => {
            if !is_spotlight(line) {
                cells.retain(|cell| !["toward", "cone"].contains(&cell.property.name.as_str()));
            }
            if let Some(i) = at(&cells, "at") {
                let shines = Cell {
                    value: read(line, SHINES).flatten(),
                    ..Cell::new(shines(), cells[i].group)
                };
                cells.insert(i + 1, shines);
            }
            if let Some(i) = at(&cells, "toward") {
                // The row before it takes it away.
                (cells[i].is_required, cells[i].automatic) = (true, None);
            }
        }
        _ => {}
    }
    cells
}

fn property(name: &str, description: String, default: Value) -> Property {
    Property {
        name: name.into(),
        description,
        default,
        role: Role::Setting,
        shared: false,
        allows: Allows::default(),
    }
}

fn angle(name: &str, description: String, [min, max]: [f64; 2]) -> Property {
    let mut property = property(name, description, Value::Number(0.0));
    let allows = &mut property.allows;
    (allows.min, allows.max, allows.step) = (Some(min), Some(max), Some(5.0));
    allows.unit = Some("degrees".into());
    property
}

fn compass(line: &str) -> Property {
    let [compass, _] = angles_of(line);
    let way = WAYS[(compass / 45.0).round() as usize % 8];
    let what = format!(
        "Where the sun stands, as on a compass: 0 is north (+Y), and 90 is east (+X). Now it \
         stands in the {way}."
    );
    // It can go on around the circle.
    angle(COMPASS, what, [-360.0, 720.0])
}

fn height() -> Property {
    let what = "How high the sun stands: 0 is at the horizon, and 90 is straight above.";
    angle(HEIGHT, what.into(), [0.0, 90.0])
}

fn shines() -> Property {
    let what = "Where its light goes.";
    let mut property = property(SHINES, what.into(), Value::Text(EVERYWHERE.into()));
    let choices = [
        (EVERYWHERE, "It shines everywhere around it."),
        (
            SPOTLIGHT,
            "It shines only toward one place, at first straight down.",
        ),
    ];
    let choices = choices.map(|(name, description)| Choice {
        name: name.into(),
        description: description.into(),
    });
    property.allows.choices = choices.into();
    property
}

/// What a line says for a row of its own. None if it has no such row.
pub fn read(line: &str, name: &str) -> Option<Option<String>> {
    match (kind(line)?, name) {
        (SUN, COMPASS) => Some(Some(angles_of(line)[0].to_string())),
        (SUN, HEIGHT) => Some(Some(angles_of(line)[1].to_string())),
        ("light", SHINES) => Some(is_spotlight(line).then(|| SPOTLIGHT.into())),
        _ => None,
    }
}

/// The line with another value in such a row. `map` says where a new spotlight can shine.
pub fn with(
    map: &Map,
    line: &str,
    name: &str,
    value: Option<&str>,
) -> Option<Result<String, String>> {
    let angle = match (kind(line)?, name) {
        (SUN, COMPASS) => 0,
        (SUN, HEIGHT) => 1,
        ("light", SHINES) => {
            return Some(match value {
                Some(SPOTLIGHT) if is_spotlight(line) => Ok(line.into()),
                Some(SPOTLIGHT) => {
                    let below = below(numbers(line, "at").unwrap_or_default(), map);
                    with_option(line, "toward", Some(&written(below)))
                }
                _ => with_option(line, "toward", None)
                    .and_then(|line| with_option(&line, "cone", None)),
            });
        }
        _ => return None,
    };
    let mut angles = angles_of(line);
    let number = value.and_then(|value| value.trim().parse().ok());
    let Some(number) = number.filter(|number: &f64| number.is_finite()) else {
        return Some(Err(format!("{name} must be a number")));
    };
    angles[angle] = number;
    let direction = written(direction(angles));
    Some(with_option(line, "direction", Some(&direction)))
}

/// The first surface under a lamp.
fn below([x, y, z]: [f64; 3], map: &Map) -> [f64; 3] {
    let start = Vec3::new(x as f32, y as f32, z as f32);
    let way = Vec3::NEG_Z * (start.z + MAX_COORDINATE);
    let hits = map.brushes.iter().filter_map(|brush| brush.hit(start, way));
    let distance = hits.map(|(share, _)| share * way.length());
    let distance = distance.min_by(f32::total_cmp);
    let distance = distance.filter(|far| *far > 0.1).unwrap_or(SPOT_LENGTH);
    let low = (z - f64::from(distance)).max(-FAR);
    [x, y, (low * 100.0).round() / 100.0]
}

fn angles_of(line: &str) -> [f64; 2] {
    angles(numbers(line, "direction").unwrap_or([0.0, 0.0, -1.0]))
}

/// Where the sun stands on a compass, and its height, from the way of its light.
fn angles([x, y, z]: [f64; 3]) -> [f64; 2] {
    let flat = x.hypot(y);
    let compass = if flat > 0.0 { (-x).atan2(-y) } else { 0.0 };
    let tidy = |angle: f64| (angle.to_degrees() * 10.0).round() / 10.0 + 0.0;
    [tidy(compass).rem_euclid(360.0), tidy((-z).atan2(flat))]
}

fn direction([compass, height]: [f64; 2]) -> [f64; 3] {
    let (compass, height) = (compass.to_radians(), height.to_radians());
    let flat = height.cos();
    let way = [-flat * compass.sin(), -flat * compass.cos(), -height.sin()];
    way.map(|n| (n * 1e4).round() / 1e4)
}

/// The line that counts, and what it says.
pub fn find_world<'a>(text: &'a str, wanted: &str) -> Option<(usize, &'a str)> {
    let lines = text.lines().enumerate();
    // It runs in every frame, and only a few lines need a closer look.
    let same = lines.filter(|(_, line)| line.trim_start().starts_with(wanted));
    let same = same.filter(|(_, line)| kind(line) == Some(wanted));
    same.last().map(|(i, line)| (i + 1, line))
}

/// Finds a line again after a change of the map. None if it is gone, or if it can't be
/// told which one it is.
fn find_line(text: &str, line: usize, wanted: &str) -> Option<usize> {
    let lines = text.lines().enumerate();
    let mut same = lines
        .filter(|(_, text)| *text == wanted)
        .map(|(i, _)| i + 1);
    let first = same.next()?;
    let mut all = std::iter::once(first).chain(same);
    let is_alone = all.clone().count() == 1;
    all.find(|found| is_alone || *found == line)
}

/// Where the light of the world goes: with others of its kind, or before everything else.
fn place_for_world(text: &str) -> usize {
    let mut last = 1;
    for (i, line) in text.lines().enumerate() {
        match kind(line) {
            Some("sun" | "sky" | "ambient") => last = i + 2,
            // Only comments can be before this one.
            Some("isotope-map") => last = i + 2,
            _ => {}
        }
    }
    last
}

fn has_only_entities(drafts: &[(usize, String)]) -> bool {
    drafts.iter().all(|(_, new)| kind(new) == Some(ENTITY))
}

impl Lights {
    /// Whether the draft that is shown has the light of the map itself as it was.
    pub fn tries_only_entities(&self) -> bool {
        has_only_entities(&self.tried)
    }
}

impl Shown {
    /// The lights that someone is changing: their lines, and what those will say.
    pub(super) fn light_drafts(&self) -> Vec<(usize, String)> {
        let Some(map) = &self.map else {
            return Vec::new();
        };
        let mut drafts = self.properties.drafts(map, &self.map_text);
        drafts.retain(|(line, new)| match kind(new) {
            Some("light" | SUN | "sky" | "ambient") => true,
            Some(ENTITY) => {
                let mut all = map.entities.iter();
                let entity = all.find(|entity| entity.line == Some(*line));
                let known = entity.and_then(|entity| self.known.types.get(&entity.type_name));
                known.is_some_and(|known| known.can_light())
            }
            _ => false,
        });
        if drafts.is_empty() {
            drafts.extend(self.lights.dragged.clone());
        }
        drafts
    }

    pub(super) fn line_of_world_light(&self) -> Option<usize> {
        Some(find_world(&self.map_text, self.lights.world?)?.0)
    }

    pub(super) fn is_world_light(&self, line: usize) -> bool {
        let is_there = |kind| find_world(&self.map_text, kind).is_some_and(|(at, _)| at == line);
        WORLD.iter().any(|(kind, ..)| is_there(kind))
    }

    /// Takes the selected light of the world out of the map.
    pub(super) fn remove_world_light(&mut self) {
        let wanted = self.lights.world.take();
        if let Some((line, text)) = wanted.and_then(|kind| find_world(&self.map_text, kind)) {
            let text = text.into();
            self.lights.changes.push(Change::Remove { line, text });
        }
    }

    /// Adds the sun, the sky or the ambient light if the map has none.
    pub(super) fn add_world_light(&mut self, wanted: &str) {
        let known = WORLD.iter().find(|(kind, ..)| *kind == wanted);
        if let Some(&(kind, _, _, text)) = known
            && find_world(&self.map_text, kind).is_none()
        {
            self.lights.changes.push(Change::Add { kind, text });
        }
    }
}

impl Editor {
    /// Runs after each frame. Returns what could not be written.
    pub(super) fn write_lights(&mut self) -> Option<String> {
        let mut refused = None;
        for change in std::mem::take(&mut self.shown.lights.changes) {
            self.is_outdated = true;
            self.shown.refused = None;
            refused = self.write_light(&change).err().or(refused);
        }
        refused
    }

    fn write_light(&mut self, change: &Change) -> Result<(), String> {
        self.edit_newest(|file, _| match change {
            Change::Add { kind, text } => match find_world(file, kind) {
                Some((line, _)) => Err(format!("line {line} of the map already has {kind}")),
                None => Ok(vec![
                    json!({ "line": place_for_world(file), "insert": [text] }),
                ]),
            },
            Change::Remove { line, text } => {
                let line = find_line(file, *line, text)
                    .ok_or("Someone else changed this light meanwhile, so it was not removed.")?;
                Ok(vec![json!({ "line": line, "remove": 1 })])
            }
        })
    }

    /// Shows lights in the 3D view while someone changes them, without writing the file.
    pub(super) fn show_draft(&mut self) -> Result<(), Error> {
        let drafts = self.shown.light_drafts();
        let shown = &mut self.shown;
        if drafts.is_empty() {
            if !std::mem::take(&mut shown.lights.tried).is_empty() {
                // Shows the file again, changed or not.
                self.work = None;
                shown.revision.clear();
                self.checked_at = None;
                self.is_outdated = true;
            }
            return Ok(());
        }
        // The final light can wait until the change is done.
        let is_busy = self.work.is_some() && shown.preparing != Some(FINAL_LIGHT);
        let Some(project) = &shown.project else {
            return Ok(());
        };
        if is_busy || shown.broken.is_some() || drafts == shown.lights.tried {
            return Ok(());
        }
        let mut lines: Vec<&str> = shown.map_text.lines().collect();
        for (line, new) in &drafts {
            // Something else could have been written since the last frame.
            let Some(old) = lines.get_mut(line - 1) else {
                return Ok(());
            };
            *old = new;
        }
        self.work = Some(Work::draft(
            shown.workspace.clone(),
            project.clone(),
            shown.name.clone(),
            lines.join("\n"),
            has_only_entities(&drafts),
            self.last_light.clone(),
        )?);
        shown.preparing = Some(DRAFT);
        shown.percent = None;
        shown.lights.tried = drafts;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_stands_where_its_light_comes_from() {
        for (way, expected) in [
            ([0.0, -1.0, 0.0], [0.0, 0.0]),
            ([-1.0, 0.0, -1.0], [90.0, 45.0]),
            ([3.0, 3.0, 0.0], [225.0, 0.0]),
            ([0.0, 0.0, -2.0], [0.0, 90.0]),
        ] {
            assert_eq!(angles(way), expected);
        }
        for compass in 0..360 {
            let wanted = [f64::from(compass), 61.5];
            assert_eq!(angles(direction(wanted)), wanted);
        }
    }

    #[test]
    fn a_line_is_found_again_only_if_it_is_clear_which_one_it_is() {
        assert_eq!(find_line("a\nb\nc", 2, "b"), Some(2));
        assert_eq!(find_line("new\na\nb", 2, "b"), Some(3));
        assert_eq!(find_line("b\nb", 2, "b"), Some(2));
        assert_eq!(find_line("a\nb\nb", 1, "b"), None);
        assert_eq!(find_line("a\nB\nc", 2, "b"), None);
    }

    #[test]
    fn a_new_spotlight_shines_on_what_is_below() {
        let map = "isotope-map 1\nspawn at 0 0 0\nbox min -1 -1 -1 max 1 1 0.5 texture a";
        let map = map_text::parse(map.as_bytes()).unwrap();
        assert_eq!(below([0.0, 0.0, 3.0], &map), [0.0, 0.0, 0.5]);
        assert_eq!(below([4.0, 0.0, 3.0], &map), [4.0, 0.0, 0.0]);
    }
}
