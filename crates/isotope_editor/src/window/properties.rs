// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel with the properties of the selected entity. Each change becomes one
//! `edit-map`, made on the newest version of the map, whoever changed that meanwhile.

use super::marks::follow_line;
use super::{Editor, Shown, entity_on, title};
use crate::blocks::written;
use crate::maps::maps_of;
use commands::Call;
use glam::Vec3;
use map_api::{Entity, Map, Spawn, Volume, VolumeKind};
use project::revision;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use ui_egui::egui::containers::menu::{MenuButton, MenuConfig};
use ui_egui::egui::{
    self, CursorIcon, Id, Key, Label, PopupCloseBehavior, Response, RichText, ScrollArea, Sense,
    TextEdit,
};
use world::{Allows, EntityTypes, Error, Property, Role, Value};

const COMMAND: &str = "edit-map";
/// How often to start again because the map changes at the same moment.
const TRIES: usize = 5;
/// How much a number changes at each step while it is dragged, and how many steps
/// come with each point.
const DRAG_STEP: f64 = 0.1;
const STEPS_PER_POINT: f32 = 0.25;
/// Dragging leaves what a number has beyond these digits.
const DIGITS: f64 = 1e6;

#[derive(Default)]
pub struct Properties {
    /// Whose properties `drafts` are, by its place in the map.
    entity: usize,
    /// What people are writing, by the name of the property.
    drafts: BTreeMap<String, Draft>,
    /// The fields with the cursor. egui says in two frames that a field lost it.
    open: HashSet<Id>,
    /// The number that is being dragged, as it was before.
    dragged: Option<f64>,
    changes: Vec<Change>,
    /// The script that someone wants to see.
    pub opens: Option<String>,
    is_drawn: bool,
}

struct Draft {
    /// The text of each field: three for a vector.
    parts: Vec<String>,
    /// What the map said before, if anything.
    before: Option<String>,
    /// Why this can't be written.
    problem: Option<String>,
}

struct Change {
    /// The version that people saw, and the place of the entity in it.
    map: Arc<Map>,
    entity: usize,
    property: String,
    /// None removes it.
    text: Option<String>,
    /// What the map said, if anything.
    before: Option<String>,
    /// Whether the control is still there, to explain what is wrong.
    is_shown: bool,
}

/// What someone sees of an entity.
struct Seen<'a> {
    map: &'a Arc<Map>,
    types: &'a EntityTypes,
    entity: usize,
}

impl Seen<'_> {
    fn entity(&self) -> &Entity {
        &self.map.entities[self.entity]
    }
}

fn value<'a>(entity: &'a Entity, property: &str) -> Option<&'a str> {
    let mut all = entity.properties.iter();
    let found = all.find(|(name, _)| name == property);
    found.map(|(_, value)| value.as_str())
}

/// What a map can choose for an entity of this type.
fn settings(types: &EntityTypes, type_name: &str) -> Vec<Property> {
    let name = Property {
        name: "name".into(),
        description: "What shapes, links and scripts call it".into(),
        default: "".into(),
        role: Role::Setting,
        allows: Allows::default(),
    };
    let own = types.get(type_name).map_or(&[][..], |t| t.properties());
    let own = own.iter().filter(|p| p.role != Role::State).cloned();
    std::iter::once(name).chain(own).collect()
}

impl Properties {
    fn draw(&mut self, ui: &mut egui::Ui, seen: &Seen) {
        self.is_drawn = true;
        if self.entity != seen.entity {
            self.finish(seen.map);
            self.entity = seen.entity;
        }
        let entity = seen.entity();
        let known = seen.types.get(&entity.type_name);
        ui.horizontal_wrapped(|ui| {
            let heading = ui.strong(&entity.type_name);
            if let Some(known) = known {
                heading.on_hover_text(known.description());
            }
            super::scripts::open_script(ui, known, &mut self.opens);
        });
        if let Some(line) = entity.line {
            ui.weak(format!("line {line} of the map"));
        }
        if known.is_none() {
            let message = "The game doesn't know this type.";
            ui.colored_label(ui.visuals().warn_fg_color, message);
        }
        let settings = settings(seen.types, &entity.type_name);
        for property in &settings {
            self.property(ui, seen, property);
        }
        for (name, text) in &entity.properties {
            if settings.iter().all(|property| property.name != *name) {
                self.unknown(ui, seen, name, text, known.is_some());
            }
        }
    }

    /// One property with its control, and what is wrong with it.
    fn property(&mut self, ui: &mut egui::Ui, seen: &Seen, property: &Property) {
        let name = &property.name;
        let text = value(seen.entity(), name);
        let mut hint = property.description.clone();
        let default = written(&property.default);
        if !default.is_empty() {
            hint += &format!("\nUnless you change it: {default}");
        }
        // Those with their default stand back.
        let label = match text {
            Some(_) => RichText::new(name),
            None => RichText::new(name).weak(),
        };
        let shown = text.unwrap_or(&default);
        match (&property.default, property.role) {
            (_, Role::Links) | (Value::Entity(_), _) => {
                ui.horizontal(|ui| {
                    ui.label(label).on_hover_text(hint);
                    let chosen = match property.role {
                        Role::Links => links(ui, seen, name, shown),
                        _ => reference(ui, seen, name, shown),
                    };
                    self.changes
                        .extend(chosen.map(|new| change(seen, name, Some(new))));
                });
            }
            (Value::Bool(_), _) => {
                let mut on = property.value(shown) == Ok(Value::Bool(true));
                let tick = ui.checkbox(&mut on, label).on_hover_text(hint);
                if tick.changed() {
                    self.changes.push(change(seen, name, Some(on.to_string())));
                }
            }
            (Value::Number(_), _) => {
                ui.horizontal(|ui| {
                    let handle = handle(ui, label, &hint);
                    let parts = vec![shown.trim().into()];
                    self.field(ui, seen, name, (0, parts), Some(&handle));
                });
            }
            (Value::Vector(_), _) => {
                ui.label(label).on_hover_text(&hint);
                let words = shown.split_whitespace().map(String::from);
                let mut parts: Vec<String> = words.collect();
                parts.resize(3, String::new());
                ui.columns_const(|columns: &mut [egui::Ui; 3]| {
                    for (i, ui) in columns.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            let handle = handle(ui, ["X", "Y", "Z"][i].into(), &hint);
                            self.field(ui, seen, name, (i, parts.clone()), Some(&handle));
                        });
                    }
                });
            }
            (Value::Text(_), _) => {
                ui.horizontal(|ui| {
                    ui.label(label).on_hover_text(hint);
                    self.field(ui, seen, name, (0, vec![shown.into()]), None);
                });
            }
        }
        let refused = self.drafts.get(name).map(|draft| draft.problem.clone());
        let problem = refused.unwrap_or_else(|| problem(seen, property, text?));
        if let Some(problem) = problem {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
    }

    /// A field for one of the `parts` of a property, and what to drag to change it.
    fn field(
        &mut self,
        ui: &mut egui::Ui,
        seen: &Seen,
        name: &str,
        (i, mut parts): (usize, Vec<String>),
        handle: Option<&Response>,
    ) {
        if let Some(draft) = self.drafts.get(name) {
            parts = draft.parts.clone();
        }
        let id = Id::unique(("property", name, i));
        let field = TextEdit::singleline(&mut parts[i]).id(id);
        let field = ui.add(field.desired_width(f32::INFINITY));
        let field = field.on_hover_text("Enter writes it, and Escape leaves it as it was");
        let mut is_new = field.changed();
        if field.has_focus() {
            self.open.insert(id);
        }
        let mut is_done = field.lost_focus() && self.open.remove(&id);
        if let Some(handle) = handle {
            if handle.drag_started() {
                self.dragged = parts[i].trim().parse().ok();
            }
            if let Some((before, way)) = self.dragged.zip(handle.total_drag_delta()) {
                let steps = f64::from((way.x * STEPS_PER_POINT).round());
                let number = before + steps * DRAG_STEP;
                parts[i] = ((number * DIGITS).round() / DIGITS).to_string();
                is_new = steps != 0.0 || self.drafts.contains_key(name);
            }
            if handle.drag_stopped() {
                self.dragged = None;
                is_done = true;
            }
        }
        if is_new {
            let before = value(seen.entity(), name).map(String::from);
            let draft = self.drafts.entry(name.into()).or_insert(Draft {
                parts: Vec::new(),
                before,
                problem: None,
            });
            (draft.parts, draft.problem) = (parts, None);
        }
        if !is_done {
            return;
        }
        if ui.input(|input| input.key_pressed(Key::Escape)) {
            self.drafts.remove(name);
        } else if let Some(draft) = self.drafts.get(name) {
            self.changes.push(Change {
                before: draft.before.clone(),
                ..change(seen, name, Some(draft.parts.join(" ")))
            });
        }
    }

    /// A property that the type doesn't have.
    fn unknown(
        &mut self,
        ui: &mut egui::Ui,
        seen: &Seen,
        name: &str,
        text: &str,
        is_mistake: bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.weak(name);
            ui.label(text);
            if is_mistake {
                let hint = "Takes this out of the map. The game does nothing with it.";
                if ui.button("Remove").on_hover_text(hint).clicked() {
                    self.changes.push(change(seen, name, None));
                }
            }
        });
        let refused = self.drafts.get(name).and_then(|d| d.problem.clone());
        let mistake = Error::UnknownProperty {
            type_name: seen.entity().type_name.clone(),
            property: name.into(),
        };
        if let Some(problem) = refused.or_else(|| is_mistake.then(|| mistake.to_string())) {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
    }

    /// Nobody can go on writing, so what is there counts.
    fn finish(&mut self, map: &Arc<Map>) {
        self.dragged = None;
        self.open.clear();
        for (property, draft) in std::mem::take(&mut self.drafts) {
            // People saw why not.
            if draft.problem.is_none() {
                self.changes.push(Change {
                    map: map.clone(),
                    entity: self.entity,
                    property,
                    text: Some(draft.parts.join(" ")),
                    before: draft.before,
                    is_shown: false,
                });
            }
        }
    }

    /// Stays with the entity in another version of the map. Returns what is lost if
    /// there is none.
    fn follow(&mut self, old: &Map, new: &Map) -> Option<String> {
        if self.drafts.is_empty() {
            return None;
        }
        if let Some(entity) = find_again(&old.entities, self.entity, &new.entities) {
            self.entity = entity;
            return None;
        }
        let written = std::mem::take(&mut self.drafts).into_iter();
        let written = written.map(|(name, draft)| format!("{name} {}", draft.parts.join(" ")));
        let written: Vec<String> = written.collect();
        Some(format!(
            "{} is no longer there, or can't be told from others. This was not written: {}",
            title(&old.entities[self.entity]),
            written.join(", ")
        ))
    }
}

fn change(seen: &Seen, property: &str, text: Option<String>) -> Change {
    Change {
        map: seen.map.clone(),
        entity: seen.entity,
        property: property.into(),
        text,
        before: value(seen.entity(), property).map(String::from),
        is_shown: true,
    }
}

/// What is wrong with a value in the map.
fn problem(seen: &Seen, property: &Property, text: &str) -> Option<String> {
    let names: Vec<&str> = match (&property.default, property.role) {
        (_, Role::Links) => text.split_whitespace().collect(),
        (Value::Entity(_), _) if !text.is_empty() => vec![text],
        _ => return property.value(text).err().map(|error| error.to_string()),
    };
    let entities = &seen.map.entities;
    let is_missing = |name: &&str| entities.iter().all(|e| value(e, "name") != Some(name));
    let missing = names.into_iter().find(is_missing)?;
    let error = Error::UnknownTarget {
        property: property.name.clone(),
        target: missing.into(),
    };
    Some(error.to_string())
}

/// A name to drag to the left or right.
fn handle(ui: &mut egui::Ui, text: RichText, hint: &str) -> Response {
    let label = Label::new(text).selectable(false).sense(Sense::drag());
    ui.add(label)
        .on_hover_text(format!("{hint}\nDrag it to the left or right to change it"))
        .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal)
}

/// The names of the entities that `is_wanted`, without repeating any.
fn names<'a>(seen: &'a Seen, is_wanted: impl Fn(&Entity) -> bool) -> BTreeSet<&'a str> {
    let entities = seen.map.entities.iter().filter(|entity| is_wanted(entity));
    let names = entities.filter_map(|entity| value(entity, "name"));
    names.filter(|name| !name.is_empty()).collect()
}

/// A list to tick any number of names. Returns the new text, if it is changed.
fn links(ui: &mut egui::Ui, seen: &Seen, id: &str, text: &str) -> Option<String> {
    let mut linked: Vec<&str> = text.split_whitespace().collect();
    let mut is_new = false;
    let title = if linked.is_empty() { "None" } else { text };
    menu(ui, id, (title, "Click to link to other entities"), |ui| {
        let can_start = |entity: &Entity| {
            let known = seen.types.get(&entity.type_name);
            known.is_none_or(|known| known.is_activatable())
        };
        let mut names = names(seen, can_start);
        // Links are separated by spaces.
        names.retain(|name| !name.contains(char::is_whitespace));
        // So that wrong ones can be removed.
        names.extend(&linked);
        if names.is_empty() {
            ui.weak("Nothing that can be activated has a name.");
        }
        for name in names {
            let mut is_linked = linked.contains(&name);
            let line = ui.checkbox(&mut is_linked, name);
            if line.on_hover_text("Tick it to link to this one").changed() {
                is_new = true;
                match is_linked {
                    true => linked.push(name),
                    false => linked.retain(|other| *other != name),
                }
            }
        }
    });
    is_new.then(|| linked.join(" "))
}

/// A list to choose one name, or none. Returns the new text, if one is clicked.
fn reference(ui: &mut egui::Ui, seen: &Seen, id: &str, text: &str) -> Option<String> {
    let mut chosen = None;
    let title = if text.is_empty() { "None" } else { text };
    menu(ui, id, (title, "Click to choose an entity"), |ui| {
        let all = std::iter::once("").chain(names(seen, |_| true));
        for name in all {
            let label = if name.is_empty() { "None" } else { name };
            let line = ui.selectable_label(name == text, label);
            if line.on_hover_text("Click to choose it").clicked() {
                chosen = Some(name.into());
                ui.close();
            }
        }
    });
    chosen
}

fn menu(
    ui: &mut egui::Ui,
    id: &str,
    (title, hint): (&str, &str),
    content: impl FnOnce(&mut egui::Ui),
) {
    let stays = PopupCloseBehavior::CloseOnClickOutside;
    let button = MenuButton::new(title).config(MenuConfig::new().close_behavior(stays));
    ui.push_id(id, |ui| {
        let (button, _) = button.ui(ui, |ui| {
            ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| content(ui));
        });
        button.on_hover_text(hint);
    });
}

/// Where an entity is in another version of a map. None if it is gone, or if it can't
/// be told which one it is.
fn find_again(old: &[Entity], i: usize, new: &[Entity]) -> Option<usize> {
    let is_same =
        |(a, b): &(&Entity, &Entity)| a.type_name == b.type_name && a.properties == b.properties;
    let start = old.iter().zip(new).take_while(is_same).count();
    if i < start {
        return Some(i);
    }
    let ends = old[start..].iter().rev().zip(new[start..].iter().rev());
    let end = ends.take_while(is_same).count();
    if i >= old.len() - end {
        return Some(i + new.len() - old.len());
    }
    let entity = &old[i];
    let only = |is_it: &dyn Fn(&Entity) -> bool| {
        let mut found = (start..new.len() - end).filter(|&i| is_it(&new[i]));
        found.next().filter(|_| found.next().is_none())
    };
    let is_alone = old.len() - end == start + 1 && new.len() - end == start + 1;
    let name = value(entity, "name");
    only(&|other| is_same(&(entity, other)))
        .or_else(|| {
            name?;
            only(&|other| other.type_name == entity.type_name && value(other, "name") == name)
        })
        // Only this one changed, perhaps its name.
        .or_else(|| only(&|other| is_alone && other.type_name == entity.type_name))
}

/// What the map says about a player start. It changes nothing.
fn player_start(ui: &mut egui::Ui, line: usize, start: &Spawn) {
    ui.strong("player start");
    ui.weak(format!("line {line} of the map"));
    let Vec3 { x, y, z } = start.position;
    ui.label(format!("at {x} {y} {z}"));
    ui.label(format!("facing {}°", start.yaw.to_degrees().round()));
}

/// The same about a ladder.
fn ladder(ui: &mut egui::Ui, line: usize, ladder: &Volume, facing: Vec3) {
    ui.strong("ladder");
    ui.weak(format!("line {line} of the map"));
    let point = |p: Vec3| format!("{} {} {}", p.x, p.y, p.z);
    ui.label(format!("min {}", point(ladder.min)));
    ui.label(format!("max {}", point(ladder.max)));
    let facing = facing.y.atan2(facing.x).to_degrees().round();
    ui.label(format!("facing {facing}°"));
}

impl Shown {
    pub(super) fn properties(&mut self, ui: &mut egui::Ui) {
        if self.light(ui) {
            return;
        }
        let Some((map, entity)) = self.map.as_ref().zip(self.entity) else {
            let line = self.line.zip(self.map.as_ref());
            if let Some((line, map)) = line {
                let is_it = |other: Option<usize>| other == Some(line);
                if let Some(start) = map.spawns.iter().find(|start| is_it(start.line)) {
                    return player_start(ui, line, start);
                }
                let volume = map.volumes.iter().find(|volume| is_it(volume.line));
                if let Some(volume) = volume
                    && let VolumeKind::Ladder { facing } = volume.kind
                {
                    return ladder(ui, line, volume, facing);
                }
            }
            ui.weak("Click an entity or a light to see its properties.");
            return;
        };
        let types = &self.known.types;
        let seen = Seen { map, types, entity };
        self.properties.draw(ui, &seen);
    }
}

impl Editor {
    /// Shows another version of the open map, with the same entity.
    pub(super) fn take_map(&mut self, map: Arc<Map>, revision: String, text: String) {
        let shown = &mut self.shown;
        if let Some(old) = &shown.map {
            let entity = shown.entity;
            let on_line = |line| entity_on(old, line) == entity;
            shown.follows_line |= shown.line.is_some_and(on_line);
            shown.entity = entity.and_then(|i| find_again(&old.entities, i, &map.entities));
            let line = (shown.line).and_then(|line| follow_line(line, &shown.map_text, &text));
            shown.line = match shown.entity {
                Some(i) => {
                    let own = line.filter(|line| entity_on(&map, *line) == Some(i));
                    own.or(map.entities[i].line)
                }
                None => line.filter(|_| entity.is_none()),
            };
            if let Some(lost) = shown.properties.follow(old, &map) {
                shown.refused = Some(lost);
            }
        }
        self.views.follow(&map, &shown.known.types);
        shown.marks.follow(&map, &shown.known.types);
        shown.map = Some(map);
        shown.map_revision = revision;
        shown.map_text = text;
    }

    /// Before the window closes or the game starts. Returns what could not be written.
    pub(super) fn finish_writing(&mut self) -> Option<String> {
        self.shown.properties.is_drawn = false;
        self.shown.lights.is_drawn = false;
        self.write_properties()
    }

    /// Runs after each frame. Returns what no control can explain any more.
    pub(super) fn write_properties(&mut self) -> Option<String> {
        let properties = &mut self.shown.properties;
        let was_drawn = std::mem::take(&mut properties.is_drawn);
        if let Some(map) = self.shown.map.as_ref().filter(|_| !was_drawn) {
            properties.finish(map);
        }
        let changes = std::mem::take(&mut properties.changes);
        let mut refused = None;
        for change in changes {
            self.is_outdated = true;
            self.shown.refused = None;
            let result = self.write(&change);
            let drafts = &mut self.shown.properties.drafts;
            let Err(problem) = result else {
                if change.is_shown {
                    drafts.remove(&change.property);
                }
                continue;
            };
            if !change.is_shown {
                let entity = title(&change.map.entities[change.entity]);
                refused = Some(format!("{entity}: {problem}"));
                continue;
            }
            let draft = drafts.entry(change.property).or_insert(Draft {
                parts: change.text.into_iter().collect(),
                before: change.before,
                problem: None,
            });
            draft.problem = Some(problem);
        }
        let lost = self.write_lights();
        refused.or(lost)
    }

    fn write(&mut self, change: &Change) -> Result<(), String> {
        let property = &change.property;
        let entity = &change.map.entities[change.entity];
        let mut settings = settings(&self.shown.known.types, &entity.type_name).into_iter();
        let setting = settings.find(|setting| setting.name == *property);
        let text = match (&change.text, &setting) {
            (Some(text), Some(setting)) => {
                let is_default = match setting.default {
                    // The list has only names that exist.
                    Value::Entity(_) => text.is_empty(),
                    _ => setting.value(text).map_err(|e| e.to_string())? == setting.default,
                };
                let is_same = change.before.as_ref() == Some(text);
                if is_same || (is_default && change.before.is_none()) {
                    return Ok(());
                }
                (!is_default).then_some(text.as_str())
            }
            (text, _) => text.as_deref(),
        };
        self.edit_newest(|properties, file, map| {
            let entity = find_again(&change.map.entities, change.entity, &map.entities);
            let entity = entity.map(|i| &map.entities[i]).ok_or(
                "someone changed the map, and this entity is no longer there, or can't be told \
                 from others",
            )?;
            let now = value(entity, property);
            if now != change.before.as_deref() {
                if let Some(draft) = properties.drafts.get_mut(property) {
                    draft.before = now.map(String::from);
                }
                let now = now.unwrap_or("its default");
                return Err(format!(
                    "Someone else changed this to {now} meanwhile. Do it again to replace that, \
                     or press Escape in the field to keep it."
                ));
            }
            let line = entity.line.unwrap_or_default();
            let old = file.lines().nth(line.saturating_sub(1)).unwrap_or_default();
            let new = map_text::with_property(old, property, text)?;
            Ok(json!({ "line": line, "remove": 1, "insert": [new] }))
        })
    }

    /// Changes the newest version of the map, in one step to undo. `edit` finds what to
    /// change there, again if someone else changes the map at the same moment.
    pub(super) fn edit_newest(
        &mut self,
        mut edit: impl FnMut(&mut Properties, &str, &Map) -> Result<Json, String>,
    ) -> Result<(), String> {
        let mut tries = 0..TRIES;
        loop {
            tries.next();
            match self.try_to_edit(&mut edit) {
                Err(Refused { is_too_old, .. }) if is_too_old && !tries.is_empty() => {}
                Err(refused) => return Err(refused.message),
                Ok(()) => return Ok(()),
            }
        }
    }

    fn try_to_edit(
        &mut self,
        edit: &mut impl FnMut(&mut Properties, &str, &Map) -> Result<Json, String>,
    ) -> Result<(), Refused> {
        let shown = &self.shown;
        let project = shown.project.clone().unwrap_or_default();
        let name = shown.name.clone();
        let read = |editor: &Self| -> Result<(String, String, Map), Refused> {
            let maps = maps_of(&editor.context, Some(&project))?;
            let file = maps.read(&name).map_err(|error| error.inside(&project))?;
            let map = map_text::parse(&file)?;
            Ok((revision(&file), String::from_utf8_lossy(&file).into(), map))
        };
        let (old_revision, file, map) = read(self)?;
        let edit = edit(&mut self.shown.properties, &file, &map)?;
        let input = json!({
            "folder": project,
            "map": name,
            "revision": old_revision,
            "edits": [edit],
        });
        let call = Call {
            command: COMMAND,
            input,
            confirmed: false,
        };
        // The panel shows the result, which would only move everything at the bottom.
        if let Err(error) = self.commands.run(&mut self.context, call) {
            let is_too_old = read(self).is_ok_and(|(now, ..)| now != old_revision);
            return Err(Refused {
                is_too_old,
                message: error.to_string(),
            });
        }
        // So that the panel has it at once. The rest follows like any other change.
        if let Ok((revision, text, map)) = read(self) {
            if let Some(old) = &self.shown.map {
                self.shown.known.follow(old, &map);
            }
            self.take_map(Arc::new(map), revision, text);
        }
        self.work = None;
        self.shown.revision.clear();
        self.checked_at = None;
        Ok(())
    }
}

struct Refused {
    message: String,
    /// The map changed at that moment.
    is_too_old: bool,
}

impl<E: ToString> From<E> for Refused {
    fn from(error: E) -> Self {
        Self {
            message: error.to_string(),
            is_too_old: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entities(text: &str) -> Vec<Entity> {
        let line = |line: &str| {
            let (type_name, name) = line.split_once(' ').unwrap_or((line, ""));
            let name = Some(name).filter(|name| !name.is_empty());
            Entity {
                line: None,
                type_name: type_name.into(),
                properties: name
                    .map(|n| ("name".into(), n.into()))
                    .into_iter()
                    .collect(),
            }
        };
        text.split(", ").map(line).collect()
    }

    #[test]
    fn an_entity_is_found_again_only_if_it_is_clear_which_one_it_is() {
        for (old, i, new, expected) in [
            ("door a, lift b", 1, "door a, lift b", Some(1)),
            // Others come and go around it.
            (
                "door a, lift, door c",
                1,
                "stop, door a, lift, stop",
                Some(2),
            ),
            ("door a, lift, door c", 1, "lift", Some(0)),
            // It moves to another place.
            ("door a, lift, door c", 1, "door x, door c, lift", Some(2)),
            // It gets another name, or something else does too.
            ("door a, lift, door c", 0, "door b, lift, door c", Some(0)),
            ("door a, door c", 0, "door b, door d", None),
            ("door a, lift", 0, "stop, door, lift", None),
            ("door a, lift", 0, "lift", None),
            ("door a, lift", 0, "lift a, lift", None),
            ("door", 0, "", None),
        ] {
            let found = find_again(&entities(old), i, &entities(new));
            assert_eq!(found, expected, "{old} -> {new}");
        }
    }
}
