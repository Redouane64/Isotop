// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel with the properties of whatever is selected: an entity, a shape, a light, or
//! several things. `sheet.rs` says which rows there are. Each change becomes one
//! `edit-map`, made on the newest version of the map, whoever changed that meanwhile.

use super::marks::follow_line;
use super::sheet::{GROUPS, Heading, SIDES, Sheet, Source, changed, filled, read};
use super::{Editor, Shown, entity_on};
use crate::maps::maps_of;
use commands::Call;
use editor_api::fields::{self, Edit, Row, Table};
use editor_api::{Icon, Open};
use map_api::{Entity, Map, PlacedModel, Reach};
use project::revision;
use serde_json::{Value as Json, json};
use shape_tools::alter::renamed;
use shape_tools::path::renamed_path;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use ui_egui::egui::{self, Align, Layout, Rect, RichText, Role, WidgetInfo};
use world::Value;

const COMMAND: &str = "edit-map";
/// How often to start again because the map changes at the same moment.
const TRIES: usize = 5;
const ICON: f32 = 16.0;
const SMALL_ICON: f32 = 12.0;

pub struct Properties {
    table: Table,
    /// The lines that `table` is about, and what they said before people began to write.
    lines: Vec<usize>,
    before: Vec<String>,
    /// The chosen point, if that is of a path.
    point: Option<usize>,
    /// What the table shows, and of which version of the map.
    sheet: Option<(Weak<Map>, Sheet)>,
    changes: Vec<Change>,
    /// The script that someone wants to see.
    pub opens: Option<String>,
    is_drawn: bool,
    /// Where the panel is, in points.
    place: Rect,
}

impl Default for Properties {
    fn default() -> Self {
        let mut table = Table::default();
        table.close(SIDES);
        Self {
            table,
            lines: Vec::new(),
            before: Vec::new(),
            point: None,
            sheet: None,
            changes: Vec::new(),
            opens: None,
            is_drawn: false,
            place: Rect::NOTHING,
        }
    }
}

struct Change {
    /// The version that people saw.
    map: Arc<Map>,
    text: String,
    /// Lines of it, and what they said before people began to write.
    lines: Vec<(usize, String)>,
    /// What a message calls them.
    title: String,
    row: String,
    default: Value,
    /// None takes it out. Or why it can't be written.
    value: Result<Option<String>, String>,
    /// Whether the row is still there, to explain what is wrong.
    is_shown: bool,
}

/// What someone clicked, other than a value.
enum Click {
    Owner(usize),
    RemoveUnknown(String),
    RemoveWorldLight,
}

impl Properties {
    /// What people are changing: the lines, and what they will say.
    pub fn drafts(&self, map: &Map, text: &str) -> Vec<(usize, String)> {
        let Some((_, sheet)) = self.sheet.as_ref().filter(|_| self.table.is_writing()) else {
            return Vec::new();
        };
        let all: Vec<&str> = text.lines().collect();
        let drafts = self.lines.iter().filter_map(|line| {
            let old = *all.get(line.checked_sub(1)?)?;
            let mut new = old.to_owned();
            for (name, value) in self.table.unwritten() {
                let property = &sheet.cell(name)?.property;
                let value = filled(old, name, value, &property.default);
                new = changed(map, &new, name, Some(&value)).ok()?;
            }
            (new != old).then_some((*line, new))
        });
        drafts.collect()
    }

    /// Before another map is opened. Groups that people closed stay so.
    pub fn leave_map(&mut self) {
        self.table.finish();
        self.lines.clear();
        self.sheet = None;
        self.changes.clear();
    }

    /// Gets ready to show these lines. Returns whether there is something to show.
    fn turn_to(&mut self, map: &Arc<Map>, source: &Source, lines: Vec<usize>) -> bool {
        self.is_drawn = true;
        if (&self.lines, self.point) != (&lines, source.point) {
            self.finish(map, source.text);
            (self.lines, self.point, self.sheet) = (lines, source.point, None);
        }
        let is_same = |(of, _): &(Weak<Map>, Sheet)| std::ptr::eq(of.as_ptr(), Arc::as_ptr(map));
        if !self.sheet.as_ref().is_some_and(is_same) {
            let sheet = Sheet::new(source, &self.lines);
            self.sheet = sheet.map(|sheet| (Arc::downgrade(map), sheet));
        }
        if !self.table.is_writing() && !self.lines.is_empty() {
            let all: Vec<&str> = source.text.lines().collect();
            let text = |line: &usize| all.get(line.wrapping_sub(1)).copied().unwrap_or_default();
            self.before = self.lines.iter().map(|line| text(line).into()).collect();
        }
        self.sheet.is_some()
    }

    fn draw(&mut self, ui: &mut egui::Ui, open: &Open) -> Vec<Edit> {
        let Some((_, sheet)) = &self.sheet else {
            return Vec::new();
        };
        let mut edits = Vec::new();
        for title in GROUPS {
            let cells = sheet.cells.iter().filter(|cell| cell.group == title);
            let rows: Vec<Row> = cells.map(|cell| cell.row()).collect();
            if !rows.is_empty() {
                edits.extend(self.table.show(ui, open, "properties", title, &rows));
            }
        }
        edits
    }

    fn unknown(&mut self, ui: &mut egui::Ui, open: &Open) -> Option<Click> {
        let (_, sheet) = self.sheet.as_ref()?;
        let mut click = None;
        for unknown in &sheet.unknown {
            let row = Row {
                is_read_only: true,
                problem: unknown.problem.clone(),
                ..Row::new(&unknown.property, Some(&unknown.value))
            };
            self.table.show(ui, open, "unknown", "", &[row]);
            if unknown.problem.is_some() {
                let hint = "Takes this out of the map. The game does nothing with it.";
                if ui.button("Remove").on_hover_text(hint).clicked() {
                    click = Some(Click::RemoveUnknown(unknown.property.name.clone()));
                }
            }
        }
        click
    }

    /// Notes what has to be written. `edits` belong to what was drawn last.
    fn note(&mut self, map: &Arc<Map>, text: &str, edits: Vec<Edit>, is_shown: bool) {
        for Edit { name, change } in edits {
            let Some((_, sheet)) = &self.sheet else {
                return;
            };
            let cell = sheet.cell(&name);
            let value = match change {
                // The 3D view asks for these.
                fields::Change::Try(_) | fields::Change::TakeBack => continue,
                fields::Change::Reset => Ok(None),
                fields::Change::Write(text) => match cell {
                    Some(cell) => cell.text(&text),
                    None => Ok(Some(text)),
                },
            };
            let lines = self.lines.iter().copied().zip(self.before.iter().cloned());
            self.changes.push(Change {
                map: map.clone(),
                text: text.into(),
                lines: lines.collect(),
                title: sheet.heading.called(),
                default: cell.map_or(Value::Text(String::new()), |c| c.property.default.clone()),
                row: name,
                value,
                is_shown,
            });
        }
    }

    /// Nobody can go on writing, so what is there counts.
    fn finish(&mut self, map: &Arc<Map>, text: &str) {
        let edits = self.table.finish();
        self.note(map, text, edits, false);
    }

    /// Stays with the same lines in another version of the map, where `again` finds them. Returns what is lost if
    /// one is gone.
    fn follow(&mut self, again: impl Fn(usize) -> Option<usize>) -> Option<String> {
        let found = self.lines.iter().zip(std::mem::take(&mut self.before));
        let found = found.map(|(line, before)| Some((again(*line)?, before)));
        if let Some(found) = found.collect::<Option<Vec<_>>>() {
            (self.lines, self.before) = found.into_iter().unzip();
            return None;
        }
        self.lines.clear();
        let (_, sheet) = self.sheet.take()?;
        let lost = self.table.finish().into_iter().filter_map(|edit| {
            let text = match edit.change {
                fields::Change::Write(text) => text,
                _ => return None,
            };
            Some(format!("{} {text}", edit.name))
        });
        let lost: Vec<String> = lost.collect();
        (!lost.is_empty()).then(|| gone(&sheet.heading.called(), &lost.join(", ")))
    }
}

fn gone(title: &str, lost: &str) -> String {
    format!(
        "{title} is no longer there, or can't be told from others. This was not written: {lost}"
    )
}

/// Where a line is in another version of a map. None if it is gone, or if it can't be told
/// which one it is.
fn find_line_again(line: usize, old: (&Map, &str), new: (&Map, &str)) -> Option<usize> {
    let ((old, old_text), (new, new_text)) = (old, new);
    let entity = |entity: &Entity| entity.line == Some(line);
    match old.entities.iter().position(entity) {
        Some(i) => new.entities[find_again(&old.entities, i, &new.entities)?].line,
        None => follow_line(line, old_text, new_text),
    }
}

fn value<'a>(entity: &'a Entity, property: &str) -> Option<&'a str> {
    let mut all = entity.properties.iter();
    let found = all.find(|(name, _)| name == property);
    found.map(|(_, value)| value.as_str())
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

impl Shown {
    /// The lines whose values Properties shows.
    fn lines_of_selected(&self, map: &Map) -> Vec<usize> {
        if self.lights.world.is_some() {
            return self.line_of_world_light().into_iter().collect();
        }
        if self.selection.len() > 1 && self.selection.last() == self.line.as_ref() {
            let mut lines = self.selection.clone();
            lines.sort_unstable();
            lines.dedup();
            return lines;
        }
        let line = match self.entity {
            Some(i) => {
                let own = self.line.filter(|_| !self.shows_owner);
                let own = own.filter(|line| entity_on(map, *line) == Some(i));
                own.or(map.entities[i].line)
            }
            None => self.line,
        };
        line.into_iter().collect()
    }

    pub(super) fn properties(&mut self, ui: &mut egui::Ui) {
        let Some(map) = self.map.clone() else {
            return;
        };
        let lines = self.lines_of_selected(&map);
        let mut properties = std::mem::take(&mut self.properties);
        properties.place = ui.clip_rect();
        let source = Source {
            map: &map,
            text: &self.map_text,
            known: &self.known,
            point: self.point,
        };
        let mut click = None;
        if properties.turn_to(&map, &source, lines)
            && let Some((_, sheet)) = &properties.sheet
        {
            self.heading(ui, &sheet.heading);
            click = click.or(self.owner(ui, sheet));
            if let [line] = properties.lines[..]
                && let Some(entity) = map.entities.iter().find(|e| e.line == Some(line))
            {
                let known = self.known.types.get(&entity.type_name);
                super::scripts::open_script(ui, known, &mut properties.opens);
            }
            self.ride_slider(ui);
            if let Some(warning) = sheet.warning {
                ui.colored_label(ui.visuals().warn_fg_color, warning);
            }
            if sheet.cells.is_empty() {
                ui.weak("They have no value in common.");
            }
            let edits = properties.draw(ui, &self.open());
            click = click.or(properties.unknown(ui, &self.open()));
            click = click.or(self.world_light(ui));
            // What someone wrote just before no longer matters if its line goes.
            if !matches!(click, Some(Click::RemoveWorldLight)) {
                properties.note(&map, &self.map_text, edits, true);
            }
        } else if self.lights.world.is_some() {
            ui.weak("The map has none.");
        } else {
            ui.weak("Click something in a view of the map or in Entities to see its properties.");
        }
        match click {
            Some(Click::Owner(entity)) => self.choose_entity(entity),
            Some(Click::RemoveUnknown(name)) => {
                let change = fields::Change::Reset;
                let edit = vec![Edit { name, change }];
                properties.note(&map, &self.map_text, edit, true);
            }
            Some(Click::RemoveWorldLight) => {
                properties.table.finish();
                self.remove_world_light();
            }
            None => {}
        }
        self.properties = properties;
    }

    /// What is selected.
    fn heading(&self, ui: &mut egui::Ui, heading: &Heading) {
        let color = heading.color.unwrap_or(ui.visuals().strong_text_color());
        ui.horizontal(|ui| {
            let icon = RichText::new(heading.icon.letter()).font(Icon::font(ICON));
            ui.label(icon.color(color)).on_hover_text(&heading.hint);
            ui.strong(&heading.title).on_hover_text(&heading.hint);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak(&heading.note);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let name = egui::Label::new(&heading.name).truncate();
                    ui.add(name).on_hover_text(&heading.hint);
                });
            });
        });
    }

    /// The entity that a shape belongs to.
    fn owner(&self, ui: &mut egui::Ui, sheet: &Sheet) -> Option<Click> {
        let (entity, title) = sheet.owner.as_ref()?;
        let clicked = ui.horizontal(|ui| {
            ui.weak(format!("Part of {title}"));
            let icon = RichText::new(Icon::Pointer.letter()).font(Icon::font(SMALL_ICON));
            let hint = "Selects this entity, and shows its properties instead";
            let button = ui.small_button(icon).on_hover_text(hint);
            let called = || WidgetInfo::labeled(Role::Button, true, format!("Go to {title}"));
            button.widget_info(called);
            button.clicked()
        });
        clicked.inner.then_some(Click::Owner(*entity))
    }

    fn world_light(&self, ui: &mut egui::Ui) -> Option<Click> {
        self.lights.world?;
        let button = ui.button("Remove");
        let hint = "Takes it out of the map. You can add it again in the list of entities.";
        let is_clicked = button.on_hover_text(hint).clicked();
        is_clicked.then_some(Click::RemoveWorldLight)
    }
}

impl Editor {
    /// Shows another version of the open map, with the same entity. `keeps_lines` is
    /// whether everything is still on its line, so nobody has to search for it.
    pub(super) fn take_map(
        &mut self,
        map: Arc<Map>,
        revision: String,
        text: String,
        keeps_lines: bool,
    ) {
        let shown = &mut self.shown;
        shown.ride = None;
        if let Some(old) = &shown.map {
            let entity = shown.entity;
            let on_line = |line| entity_on(old, line) == entity;
            shown.follows_line |= shown.line.is_some_and(on_line);
            shown.entity = match keeps_lines {
                true => entity.filter(|i| *i < map.entities.len()),
                false => entity.and_then(|i| find_again(&old.entities, i, &map.entities)),
            };
            let versions = ((&**old, &*shown.map_text), (&*map, &*text));
            let again = |line: usize| match keeps_lines {
                true => Some(line),
                false => find_line_again(line, versions.0, versions.1),
            };
            let line = shown.line.and_then(again);
            shown.selection = shown.selection.iter().copied().filter_map(again).collect();
            shown.line = match shown.entity {
                Some(i) => {
                    let own = line.filter(|line| entity_on(&map, *line) == Some(i));
                    own.or(map.entities[i].line)
                }
                None => line.filter(|_| entity.is_none()),
            };
            if let Some(lost) = shown.properties.follow(again) {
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
        self.write_properties()
    }

    /// Someone presses the mouse outside of the panel, such as to drag what they have just
    /// changed. That must begin with what they wrote.
    pub(super) fn leave_properties(&mut self, scale: f32) {
        let properties = &mut self.shown.properties;
        let is_outside = !properties.place.contains(self.pointer / scale);
        if !is_outside || !properties.table.is_writing() || self.egui.has_menu() {
            return;
        }
        if let Some(map) = &self.shown.map {
            let edits = properties.table.leave();
            properties.note(map, &self.shown.map_text, edits, true);
        }
        // The rows can go at once, so it isn't enough that they say what is wrong.
        let refused = self.write_changes(true);
        if refused.is_some() {
            self.shown.refused = refused;
        }
    }

    /// Runs after each frame. Returns what no control can explain any more.
    pub(super) fn write_properties(&mut self) -> Option<String> {
        let properties = &mut self.shown.properties;
        let was_drawn = std::mem::take(&mut properties.is_drawn);
        if let Some(map) = self.shown.map.as_ref().filter(|_| !was_drawn) {
            properties.finish(map, &self.shown.map_text);
            properties.place = Rect::NOTHING;
            self.shown.ride = None;
        }
        let refused = self.write_changes(false);
        let lost = self.write_lights();
        refused.or(lost)
    }

    /// Returns what no row explains, or everything that is refused.
    fn write_changes(&mut self, wants_all: bool) -> Option<String> {
        let mut refused = None;
        for change in std::mem::take(&mut self.shown.properties.changes) {
            self.is_outdated = true;
            self.shown.refused = None;
            let (problem, is_gone) = match self.write(&change) {
                Ok(()) => continue,
                Err(refused) => refused,
            };
            if !change.is_shown || is_gone || wants_all {
                refused = Some(match is_gone {
                    true => problem.clone(),
                    false => format!("{}: {problem}", change.title),
                });
            }
            if change.is_shown {
                self.shown.properties.table.refused(&change.row, problem);
            }
        }
        refused
    }

    /// Returns why it can't, and whether that is because a line is gone.
    fn write(&mut self, change: &Change) -> Result<(), (String, bool)> {
        let value = change.value.clone().map_err(|problem| (problem, false))?;
        let mut is_gone = false;
        let types = self.shown.known.types.clone();
        let done = self.edit_newest(|file, map| {
            let lines: Vec<&str> = file.lines().collect();
            let mut edits = Vec::new();
            for (line, before) in &change.lines {
                let old = (&*change.map, change.text.as_str());
                let line = find_line_again(*line, old, (map, file));
                is_gone = line.is_none();
                let line = line.ok_or_else(|| {
                    let value = value.as_deref().unwrap_or("its default");
                    gone(&change.title, &format!("{} {value}", change.row))
                })?;
                let old = *lines.get(line - 1).ok_or("the map is shorter now")?;
                let now = read(old, &change.row);
                let fill = |value: &String| filled(old, &change.row, value, &change.default);
                let value = value.as_ref().map(fill);
                if now == value {
                    continue;
                }
                if now != read(before, &change.row) {
                    let now = now.as_deref().unwrap_or("its default");
                    return Err(format!(
                        "Someone else changed this to {now} meanwhile. Do it again to replace \
                         that, or press Escape in the field to keep it."
                    ));
                }
                if let (Some(new), [_], "name") = (&value, &change.lines[..], &*change.row)
                    && map.entities.iter().any(|entity| entity.line == Some(line))
                {
                    // What means it by its name has to follow, or the map breaks.
                    let all = renamed((map, file), line, new, &types)?.into_iter();
                    let all = all.filter(|(line, new)| lines.get(line - 1) != Some(&&**new));
                    let edit = |(line, new)| json!({ "line": line, "remove": 1, "insert": [new] });
                    return Ok(all.map(edit).collect());
                }
                if let (Some(new), [_], "path") = (&value, &change.lines[..], &*change.row)
                    && map.paths.iter().any(|path| path.line == Some(line))
                {
                    let all = renamed_path((map, file), line, new, &types)?.into_iter();
                    let edit = |(line, new)| json!({ "line": line, "remove": 1, "insert": [new] });
                    return Ok(all.map(edit).collect());
                }
                let new = changed(map, old, &change.row, value.as_deref())?;
                edits.push(json!({ "line": line, "remove": 1, "insert": [new] }));
            }
            Ok(edits)
        });
        done.map_err(|problem| (problem, is_gone))
    }

    /// Changes the newest version of the map, in one step to undo. `edit` finds what to
    /// change there, again if someone else changes the map at the same moment.
    pub(super) fn edit_newest(
        &mut self,
        mut edit: impl FnMut(&str, &Map) -> Result<Vec<Json>, String>,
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
        edit: &mut impl FnMut(&str, &Map) -> Result<Vec<Json>, String>,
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
        let edits = edit(&file, &map)?;
        if edits.is_empty() {
            return Ok(());
        }
        let is_replaced = |edit: &Json| edit["remove"] == 1 && edit["insert"][0].is_string();
        let keeps_lines = edits.iter().all(is_replaced);
        let input = json!({
            "folder": project,
            "map": name,
            "revision": old_revision,
            "edits": edits,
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
        if let Ok((revision, text, mut map)) = read(self) {
            if let Some(old) = &self.shown.map {
                keep_models(&old.models, &mut map.models);
                self.shown.known.follow(old, &map);
            }
            self.take_map(Arc::new(map), revision, text, keeps_lines);
        }
        self.work = None;
        self.shown.revision.clear();
        self.checked_at = None;
        Ok(())
    }
}

/// Until their files are read again, models look as they did, wherever they are now.
fn keep_models(old: &[PlacedModel], new: &mut [PlacedModel]) {
    let mut known = HashMap::new();
    for model in old {
        if let Some(shape) = &model.shape {
            known.entry(&model.name).or_insert((shape, None));
        }
    }
    let place = |m: &PlacedModel| (m.position, m.rotation, m.scale, m.solid);
    for model in new {
        let Some((shape, reach)) = known.get_mut(&model.name) else {
            continue;
        };
        model.shape = Some(shape.clone());
        // Most stay where they are, and only the others take a while.
        let is_same = |old: &&PlacedModel| old.name == model.name && place(old) == place(model);
        if let Some(old) = old.iter().find(is_same) {
            model.brushes = old.brushes.clone();
            continue;
        }
        let reach = reach.get_or_insert_with(|| {
            // Nearly the same, because the shape has only what is opaque.
            let reach = Reach::of(shape.opaque.as_flattened().iter().copied());
            reach.or_else(|| Reach::of(shape.corners()))
        });
        let brush = reach.as_ref().and_then(|reach| reach.place(model));
        model.brushes.extend(brush);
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
    fn a_model_that_moves_keeps_its_shape_until_its_file_is_read_again() {
        let models = |lines: &str| {
            let text = format!("isotope-map 1\nspawn at 0 0 0\n{lines}");
            map_text::parse(text.as_bytes()).unwrap().models
        };
        let mut old = models("model a at 0 0 0\nmodel lost at 0 0 0");
        let shape = map_api::ModelShape {
            min: glam::Vec3::NEG_ONE,
            max: glam::Vec3::ONE,
            opaque: Vec::new(),
        };
        old[0].shape = Some(shape.into());
        let mut new = models("model lost at 1 0 0\nmodel a at 5 0 0\nmodel b at 2 0 0");
        keep_models(&old, &mut new);
        let have_shapes = [0, 1, 2].map(|i| new[i].shape.is_some());
        assert_eq!(have_shapes, [false, true, false]);
        let (min, _) = new[1].brushes[0].bounds();
        assert!(
            min.distance(glam::Vec3::new(4.0, -1.0, -1.0)) < 1e-5,
            "{min}"
        );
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
