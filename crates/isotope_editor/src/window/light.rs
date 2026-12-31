// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel with the values of a light: a lamp of the map, or the sun, the sky and the
//! light that reaches everywhere. While someone changes one, the 3D view shows it
//! already. Once they let go, it becomes one `edit-map` of its line.

use super::follow::Work;
use super::*;
use editor_api::choose_material;
use map_api::MAX_COORDINATE;
use map_text::{kind, option, with_option};
use std::ops::RangeInclusive;
use ui_egui::egui::DragValue;

pub const SUN: &str = "sun";
/// Those that have no place in the map: the statement, its name, what adds it, and the
/// line for that.
const WORLD: [(&str, &str, &str, &str); 3] = [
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
/// In the list of entities, with the heading.
pub const ROWS: usize = WORLD.len() + 1;

/// Below a lamp without a floor.
const SPOT_LENGTH: f32 = 3.0;
const FAR: f64 = MAX_COORDINATE as f64;
const WHITE: [f64; 3] = [255.0; 3];
/// Clockwise from the north, as on a compass.
const COMPASS: [&str; 8] = [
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
    draft: Option<Draft>,
    /// The line of a lamp that someone drags, and what it will say.
    pub dragged: Option<(usize, String)>,
    changes: Vec<Change>,
    /// The line that the 3D view shows, which the file doesn't have yet.
    tried: Option<String>,
    pub is_drawn: bool,
}

/// What someone is changing in a line.
struct Draft {
    line: usize,
    /// What the line says before that.
    text: String,
    /// New values of its options. None removes one.
    values: Vec<(&'static str, Option<String>)>,
    /// Where the sun stands. The line can't keep it if that is straight above.
    angles: Option<[f64; 2]>,
}

enum Change {
    Values(Draft),
    Add {
        kind: &'static str,
        text: &'static str,
    },
    Remove {
        line: usize,
        text: String,
    },
}

impl Draft {
    fn new(line: usize, text: &str) -> Self {
        Self {
            line,
            text: text.into(),
            values: Vec::new(),
            angles: None,
        }
    }

    fn get(&self, name: &str) -> Option<Vec<&str>> {
        let mut values = self.values.iter();
        match values.find(|(other, _)| *other == name) {
            Some((_, value)) => Some(value.as_ref()?.split_whitespace().collect()),
            None => option(&self.text, name),
        }
    }

    /// `default` counts if the line says nothing.
    fn numbers<const N: usize>(&self, name: &str, default: [f64; N]) -> [f64; N] {
        let Some(words) = self.get(name) else {
            return default;
        };
        std::array::from_fn(|i| {
            let number = words.get(i).and_then(|word| word.parse().ok());
            number.unwrap_or(default[i])
        })
    }

    fn set(&mut self, name: &'static str, value: Option<String>) {
        self.values.retain(|(other, _)| *other != name);
        self.values.push((name, value));
    }

    fn set_numbers(&mut self, name: &'static str, new: &[f64]) {
        // Without the difference between 0 and -0.
        let words: Vec<String> = new.iter().map(|n| (n + 0.0).to_string()).collect();
        self.set(name, Some(words.join(" ")));
    }

    /// The whole line with the new values.
    fn new_text(&self) -> Result<String, String> {
        let mut text = self.text.clone();
        for (name, value) in &self.values {
            text = with_option(&text, name, value.as_deref())?;
        }
        Ok(text)
    }
}

impl Lights {
    /// Draws the controls of a line, and notes what they change.
    fn edit(
        &mut self,
        ui: &mut egui::Ui,
        (line, text): (usize, &str),
        draw: impl FnOnce(&mut egui::Ui, &mut Draft),
    ) {
        self.is_drawn = true;
        let old = self.draft.take();
        // Someone else can change the map meanwhile, also this line.
        let is_same = |draft: &Draft| draft.line == line || draft.text == text;
        let mut draft = match old {
            Some(draft) if is_same(&draft) => draft,
            old => {
                self.changes.extend(old.map(Change::Values));
                Draft::new(line, text)
            }
        };
        ui.push_id((kind(text), line), |ui| draw(ui, &mut draft));
        let is_cancelled = ui.input(|input| input.key_pressed(egui::Key::Escape));
        if draft.values.is_empty() || is_cancelled {
            return;
        }
        let is_held = ui.input(|input| input.pointer.any_down());
        if is_held || ui.ctx().text_edit_focused() {
            self.draft = Some(draft);
        } else {
            self.changes.push(Change::Values(draft));
        }
    }
}

/// A number to drag, or to click and write. Returns whether it changed.
fn drag(
    ui: &mut egui::Ui,
    number: &mut f64,
    range: RangeInclusive<f64>,
    speed: f64,
    (before, after): (&str, &str),
    hint: &str,
) -> bool {
    let drag = DragValue::new(number)
        .range(range)
        .clamp_existing_to_range(false)
        .speed(speed)
        // Otherwise it loses digits when someone only clicks it.
        .custom_formatter(|number, _| number.to_string())
        .prefix(before)
        .suffix(after);
    ui.add(drag).on_hover_text(hint).changed()
}

/// A label, and an option with one number.
fn number(
    ui: &mut egui::Ui,
    draft: &mut Draft,
    name: &'static str,
    default: f64,
    (range, speed, unit): (RangeInclusive<f64>, f64, &str),
    hint: &str,
) {
    ui.horizontal(|ui| {
        ui.label(name).on_hover_text(hint);
        let mut value = draft.numbers(name, [default]);
        if drag(ui, &mut value[0], range, speed, ("", unit), hint) {
            draft.set_numbers(name, &value);
        }
    });
}

fn color(ui: &mut egui::Ui, draft: &mut Draft, name: &'static str, default: [f64; 3], hint: &str) {
    let mut rgb = draft.numbers(name, default).map(|n| n.round() as u8);
    let button = ui.color_edit_button_srgb(&mut rgb);
    if button.on_hover_text(hint).changed() {
        draft.set_numbers(name, &rgb.map(f64::from));
    }
}

fn color_and_brightness(ui: &mut egui::Ui, draft: &mut Draft) {
    ui.horizontal(|ui| {
        ui.label("color");
        color(
            ui,
            draft,
            "color",
            WHITE,
            "Its color. Click to choose another.",
        );
    });
    let hint = "How bright it is. 1 is normal, and rooms often need 2 to 10.";
    number(ui, draft, "brightness", 1.0, (0.0..=100.0, 0.05, ""), hint);
}

/// `map` says where a new spotlight can shine.
fn lamp(ui: &mut egui::Ui, draft: &mut Draft, map: &Map) {
    color_and_brightness(ui, draft);
    ui.horizontal(|ui| {
        let hint = "Where its light ends";
        number(ui, draft, "radius", 1.0, (0.01..=FAR, 0.1, " m"), hint);
        let hint = "How large the shining ball is. A larger one has softer shadows.";
        number(ui, draft, "size", 0.1, (0.0..=10.0, 0.01, " m"), hint);
    });
    let is_spot = draft.get("toward").is_some();
    ui.horizontal_wrapped(|ui| {
        let all = ui.radio(!is_spot, "All directions");
        if all.on_hover_text("Shines everywhere around it").clicked() && is_spot {
            draft.set("toward", None);
            draft.set("cone", None);
        }
        let hint = "Shines only toward one place, at first straight down";
        let spot = ui.radio(is_spot, "Spotlight").on_hover_text(hint);
        if spot.clicked() && !is_spot {
            let below = below(draft.numbers("at", [0.0; 3]), map);
            draft.set_numbers("toward", &below);
        }
    });
    if draft.get("toward").is_none() {
        return;
    }
    let hint = "The place that it points to, in metres";
    ui.label("toward").on_hover_text(hint);
    ui.horizontal(|ui| {
        let mut place = draft.numbers("toward", [0.0; 3]);
        let mut is_new = false;
        for (number, axis) in place.iter_mut().zip(["X ", "Y ", "Z "]) {
            is_new |= drag(ui, number, -FAR..=FAR, 0.05, (axis, ""), hint);
        }
        if is_new {
            draft.set_numbers("toward", &place);
        }
    });
    let hint = "How wide it shines, from edge to edge";
    number(ui, draft, "cone", 60.0, (1.0..=180.0, 0.5, "°"), hint);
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

fn sun(ui: &mut egui::Ui, draft: &mut Draft) {
    let angles = angles(draft.numbers("direction", [0.0, 0.0, -1.0]));
    let mut angles = draft.angles.unwrap_or(angles);
    let hint = "Where the sun stands, as on a compass: 0 is north (+Y), 90 is east (+X)";
    let mut is_new = false;
    ui.horizontal(|ui| {
        ui.label("compass").on_hover_text(hint);
        // It can go on around the circle.
        is_new |= drag(ui, &mut angles[0], -360.0..=720.0, 0.5, ("", "°"), hint);
        let eighth = (angles[0].rem_euclid(360.0) / 45.0).round() as usize % 8;
        ui.label(COMPASS[eighth]);
    });
    let hint = "How high it stands: 0 is at the horizon, 90 is straight above";
    ui.horizontal(|ui| {
        ui.label("height").on_hover_text(hint);
        is_new |= drag(ui, &mut angles[1], 0.0..=90.0, 0.5, ("", "°"), hint);
    });
    if is_new {
        draft.set_numbers("direction", &direction(angles));
        draft.angles = Some(angles);
    }
    color_and_brightness(ui, draft);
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

fn sky(ui: &mut egui::Ui, draft: &mut Draft, open: &Open) {
    color_and_brightness(ui, draft);
    ui.weak("What players see of it:");
    for (name, hint) in [
        (
            "top",
            "The color straight above. Without it, it follows from the light.",
        ),
        (
            "horizon",
            "The color at the horizon. Without it, it follows from the light.",
        ),
    ] {
        ui.horizontal(|ui| {
            let light = draft.numbers("color", WHITE);
            let mut is_on = draft.get(name).is_some();
            if ui.checkbox(&mut is_on, name).on_hover_text(hint).changed() {
                match is_on {
                    true => draft.set_numbers(name, &light),
                    false => draft.set(name, None),
                }
            }
            if is_on {
                color(ui, draft, name, light, hint);
            }
        });
    }
    let mut name = draft.get("texture").unwrap_or_default().join(" ");
    ui.horizontal(|ui| {
        let hint = "A picture that goes around the horizon";
        ui.label("picture").on_hover_text(hint);
        let hint = "Takes the picture away, so that only the colors are left";
        if !name.is_empty() && ui.small_button("Clear").on_hover_text(hint).clicked() {
            draft.set("texture", None);
        }
    });
    if choose_material(ui, "sky-texture", open, &mut name) {
        draft.set("texture", Some(name));
    }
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

impl Shown {
    /// The light that someone is changing: its line, and what that will say.
    pub(super) fn light_draft(&self) -> Option<(usize, String)> {
        let Some(draft) = &self.lights.draft else {
            return self.lights.dragged.clone();
        };
        let line = find_line(&self.map_text, draft.line, &draft.text)?;
        Some((line, draft.new_text().ok()?))
    }

    pub(super) fn line_of_world_light(&self) -> Option<usize> {
        Some(find_world(&self.map_text, self.lights.world?)?.0)
    }

    pub(super) fn is_world_light(&self, line: usize) -> bool {
        let is_there = |kind| find_world(&self.map_text, kind).is_some_and(|(at, _)| at == line);
        WORLD.iter().any(|(kind, ..)| is_there(kind))
    }

    /// The light that is selected. Returns whether there is one.
    pub(super) fn light(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(map) = self.map.clone() else {
            return false;
        };
        if self.lights.world.is_some() {
            self.world_light(ui);
            return true;
        }
        let is_lamp = |line: &usize| map.lights.iter().any(|light| light.line == Some(*line));
        let line = self.line.filter(|_| self.entity.is_none()).filter(is_lamp);
        let Some(line) = line else {
            return false;
        };
        ui.strong("light");
        ui.weak(format!("line {line} of the map"));
        let text = self.map_text.lines().nth(line - 1).unwrap_or_default();
        let edit = |ui: &mut egui::Ui, draft: &mut Draft| lamp(ui, draft, &map);
        self.lights.edit(ui, (line, text), edit);
        true
    }

    fn world_light(&mut self, ui: &mut egui::Ui) {
        let mut all = WORLD.iter();
        let Some((wanted, name, ..)) = all.find(|(kind, ..)| Some(*kind) == self.lights.world)
        else {
            return;
        };
        ui.strong(*name);
        let Some((line, text)) = find_world(&self.map_text, wanted) else {
            ui.weak("The map has none.");
            return;
        };
        ui.weak(format!("line {line} of the map"));
        let mut lights = std::mem::take(&mut self.lights);
        lights.edit(ui, (line, text), |ui, draft| match *wanted {
            "sun" => sun(ui, draft),
            "sky" => sky(ui, draft, &self.open()),
            _ => {
                let hint = "Light that reaches everywhere, also into every shadow. A little is \
                            enough.";
                color(ui, draft, "ambient", [0.0; 3], hint);
            }
        });
        self.lights = lights;
        ui.separator();
        let button = ui.button("Remove");
        let hint = "Takes it out of the map. You can add it again in the list of entities.";
        if button.on_hover_text(hint).clicked() {
            // What someone wrote just before no longer matters.
            let is_of_other =
                |change: &Change| !matches!(change, Change::Values(draft) if draft.line == line);
            self.lights.changes.retain(is_of_other);
            let text = text.into();
            self.lights.changes.push(Change::Remove { line, text });
            self.lights.world = None;
        }
    }

    /// One of `ROWS`, after the entities.
    pub(super) fn world_light_row(&mut self, ui: &mut egui::Ui, row: usize) {
        let Some((kind, name, add, text)) = row.checked_sub(1).map(|i| WORLD[i]) else {
            // As high as the others.
            ui.horizontal(|ui| ui.strong("Light of the world"));
            return;
        };
        let is_there = find_world(&self.map_text, kind).is_some();
        let is_open = is_there && self.lights.world == Some(kind);
        let (label, hint) = match is_there {
            true => (RichText::new(name), "Shows its values in Properties"),
            false => (
                RichText::new(format!("+ {add}")).weak(),
                "The map has none. Click to add it, and change it in Properties.",
            ),
        };
        let label = ui.selectable_label(is_open, label);
        if label.on_hover_text(hint).clicked() {
            (self.entity, self.line) = (None, None);
            self.lights.world = (!is_open).then_some(kind);
            if !is_there {
                self.lights.changes.push(Change::Add { kind, text });
            }
        }
    }
}

impl Editor {
    /// Runs after each frame. Returns what could not be written.
    pub(super) fn write_lights(&mut self) -> Option<String> {
        let lights = &mut self.shown.lights;
        if !std::mem::take(&mut lights.is_drawn) {
            // Nobody can go on changing it, so what is there counts.
            lights
                .changes
                .extend(lights.draft.take().map(Change::Values));
        }
        let mut refused = None;
        for change in std::mem::take(&mut lights.changes) {
            self.is_outdated = true;
            self.shown.refused = None;
            refused = self.write_light(&change).err().or(refused);
        }
        refused
    }

    fn write_light(&mut self, change: &Change) -> Result<(), String> {
        let new = match change {
            Change::Values(draft) => Some(draft.new_text()?),
            _ => None,
        };
        let (line, text) = match change {
            Change::Values(draft) if new.as_ref() == Some(&draft.text) => return Ok(()),
            Change::Values(Draft { line, text, .. }) | Change::Remove { line, text } => {
                (*line, text)
            }
            Change::Add { kind, text } => {
                return self.edit_newest(|_, file, _| match find_world(file, kind) {
                    Some((line, _)) => Err(format!("line {line} of the map already has {kind}")),
                    None => Ok(json!({ "line": place_for_world(file), "insert": [text] })),
                });
            }
        };
        self.edit_newest(|_, file, _| {
            let line = find_line(file, line, text).ok_or_else(|| {
                let what = new.as_deref().unwrap_or("its removal");
                format!("Someone else changed this light meanwhile. This was not written: {what}")
            })?;
            let new: Vec<&String> = new.iter().collect();
            Ok(json!({ "line": line, "remove": 1, "insert": new }))
        })
    }

    /// Shows a light in the 3D view while someone changes it, without writing the file.
    pub(super) fn show_draft(&mut self) -> Result<(), Error> {
        let shown = &mut self.shown;
        if shown.lights.draft.is_none() && shown.lights.dragged.is_none() {
            if shown.lights.tried.take().is_some() {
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
        let is_new = |(_, new): &(_, String)| Some(new) != shown.lights.tried.as_ref();
        let draft = shown.light_draft().filter(is_new);
        let (Some((line, new)), Some(project)) = (draft, &shown.project) else {
            return Ok(());
        };
        if is_busy || shown.broken.is_some() {
            return Ok(());
        }
        let mut lines: Vec<&str> = shown.map_text.lines().collect();
        // Something else could have been written since the last frame.
        let Some(old) = lines.get_mut(line - 1) else {
            return Ok(());
        };
        *old = &new;
        self.work = Some(Work::draft(
            shown.workspace.clone(),
            project.clone(),
            shown.name.clone(),
            lines.join("\n"),
            self.last_light.clone(),
        )?);
        shown.preparing = Some(DRAFT);
        shown.percent = None;
        shown.lights.tried = Some(new);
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
