// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A table of values with the right control for each, the same way everywhere in the
//! editor. It changes nothing itself: it returns what people changed.

mod controls;
mod numbers;

use crate::Open;
use egui::{Id, Key, Ui};
use numbers::{step, stepped, within};
use std::collections::{BTreeMap, BTreeSet};
use world::{Property, Value};

/// After the last step with the wheel or a key, in seconds. Then they become one edit.
const REST: f64 = 0.4;
/// A key that is held begins to repeat after `REST`, and then this often.
const REPEAT: f64 = 0.05;
/// How long to show what was written until the map says it too.
const PATIENCE: f64 = 1.0;

/// A number that everything keeps as it has it.
pub const KEPT: &str = "_";

/// One value of what is selected.
pub struct Row<'a> {
    pub property: &'a Property,
    /// What the map says. None: the default counts.
    pub value: Option<&'a str>,
    /// Several things are selected and don't agree. For three numbers of which some agree,
    /// `value` can have [`KEPT`] in place of the others.
    pub is_mixed: bool,
    /// It can't go back to the default, because the map has to say something.
    pub is_required: bool,
    pub is_read_only: bool,
    /// Why the value can't work.
    pub problem: Option<String>,
    /// For links and references: the names to choose from.
    pub names: Vec<&'a str>,
    /// What happens without a value, if that isn't the default. It then stands where the
    /// value would, and the default is what people begin with.
    pub automatic: Option<&'a str>,
}

impl<'a> Row<'a> {
    pub fn new(property: &'a Property, value: Option<&'a str>) -> Self {
        Self {
            property,
            value,
            is_mixed: false,
            is_required: false,
            is_read_only: false,
            problem: None,
            names: Vec::new(),
            automatic: None,
        }
    }

    /// What happens without a value, if there is none.
    fn automatic(&self) -> Option<&'a str> {
        self.automatic
            .filter(|_| self.value.is_none() && !self.is_mixed)
    }

    /// Three for a vector. Empty where things don't agree, or if there is no value.
    fn parts(&self) -> Vec<String> {
        let default = written(&self.property.default);
        let text = match self.value {
            // Of three numbers, some can be the same everywhere.
            Some(value) if self.is_mixed && !value.contains(KEPT) => "",
            Some(value) => value,
            None if self.is_mixed || self.automatic.is_some() => "",
            None => &default,
        };
        split(self.property, text)
    }

    /// What a step starts from if the field is empty.
    fn start(&self, part: usize) -> Option<f64> {
        let default = written(&self.property.default);
        let texts = [self.value.unwrap_or_default(), &default];
        let mut numbers = texts
            .iter()
            .map(|text| split(self.property, text)[part].parse());
        numbers.find_map(Result::ok)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    /// Of the property.
    pub name: String,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// People are still dragging or turning the wheel. The 3D view can show it already.
    /// One of the others follows.
    Try(String),
    /// Belongs into the map, as one step to undo. It can be the same as the default. If
    /// things don't agree, [`KEPT`] stands for each number of three that nobody wrote.
    Write(String),
    /// Back to the default, so the map doesn't have to say it.
    Reset,
    /// What was tried doesn't count. The map stays as it is.
    TakeBack,
}

/// Remembers what people are writing. Keep one for each panel.
#[derive(Default)]
pub struct Table {
    /// By the name of the property.
    drafts: BTreeMap<String, Draft>,
    /// The titles of the groups that people closed.
    closed: BTreeSet<String>,
    focused: Option<Id>,
    held: Option<Held>,
    /// Less than a step, from the wheel or from dragging.
    rest: f64,
    /// When the wheel last scrolled the panel.
    scrolled: f64,
    /// In the list of names that is open.
    search: String,
    is_search_new: bool,
    edits: Vec<Edit>,
}

#[derive(Default)]
struct Draft {
    /// The text of each field. Empty if only the problem matters.
    parts: Vec<String>,
    /// What to do with it once people leave it. None if they did.
    next: Option<Next>,
    /// Whether the 3D view can show something that the map doesn't have.
    is_tried: bool,
    /// When it is done without leaving the field.
    due: Option<f64>,
    /// What the map said when it was written, and when that was.
    written: Option<(Option<String>, f64)>,
    problem: Option<String>,
}

enum Next {
    Write(String),
    Reset,
    /// It is what the map says.
    Nothing,
    /// The text, and why it can't be written.
    Wrong(String, String),
}

/// An arrow key.
struct Held {
    key: Key,
    next: f64,
}

/// As a map writes it.
fn written(value: &Value) -> String {
    match value {
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::Text(value) => value.clone(),
        Value::Vector(value) => format!("{} {} {}", value.x, value.y, value.z),
        Value::Entity(_) => String::new(),
    }
}

fn split(property: &Property, text: &str) -> Vec<String> {
    if !matches!(property.default, Value::Vector(_)) {
        return vec![text.into()];
    }
    let words = text.split_whitespace();
    let words = words.map(|word| if word == KEPT { "" } else { word });
    let mut parts: Vec<String> = words.map(String::from).collect();
    parts.resize(3, String::new());
    parts
}

impl Table {
    /// Draws a titled group of rows, and returns what people changed, in order. Without a
    /// title, the rows are always open. `id` tells the table from others in the window: it
    /// must stay the same while the map changes, so that people can go on writing. Call
    /// [`Self::finish`] before the rows belong to something else.
    ///
    /// A table can have several groups, but only one row for each name.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        open: &Open,
        id: &str,
        title: &str,
        rows: &[Row],
    ) -> Vec<Edit> {
        if ui.input(|input| input.key_pressed(Key::Tab)) {
            // egui goes backward only in the next frame.
            ui.ctx().request_repaint();
        }
        let is_open = title.is_empty() || self.header(ui, id, title);
        for row in rows {
            self.follow(ui, row);
            let has_focus = is_open && self.row(ui, open, id, row);
            self.settle(ui, row, has_focus);
        }
        if is_open {
            // Between this group and the next.
            ui.add_space(4.0);
        }
        std::mem::take(&mut self.edits)
    }

    /// Nobody can go on writing, such as when something else gets selected. Returns what
    /// was typed and is not written yet.
    pub fn finish(&mut self) -> Vec<Edit> {
        (self.held, self.focused, self.rest) = (None, None, 0.0);
        let drafts = std::mem::take(&mut self.drafts).into_iter();
        let edits = drafts.filter_map(|(name, draft)| {
            let change = match draft.next? {
                Next::Write(text) | Next::Wrong(text, _) => Change::Write(text),
                Next::Reset => Change::Reset,
                Next::Nothing if draft.is_tried => Change::TakeBack,
                Next::Nothing => return None,
            };
            Some(Edit { name, change })
        });
        edits.collect()
    }

    /// People begin with something else, but the rows stay, so [`Self::refused`] can still
    /// show what they typed. Returns that. What is no number stays, until its row is left.
    pub fn leave(&mut self) -> Vec<Edit> {
        let mut edits = Vec::new();
        for (name, draft) in &mut self.drafts {
            let change = match &draft.next {
                Some(Next::Write(text)) => Change::Write(text.clone()),
                Some(Next::Reset) => Change::Reset,
                Some(Next::Nothing) if draft.is_tried => Change::TakeBack,
                _ => continue,
            };
            (draft.next, draft.is_tried, draft.due) = (None, false, None);
            // The next frame forgets it, unless it is refused before that.
            draft.written = Some((None, f64::NEG_INFINITY));
            let name = name.clone();
            edits.push(Edit { name, change });
        }
        edits
    }

    /// What people are changing and have not written yet, as far as it can be written. The
    /// 3D view can show it already.
    pub fn unwritten(&self) -> impl Iterator<Item = (&str, &str)> {
        self.drafts.iter().filter_map(|(name, draft)| {
            let Some(Next::Write(text)) = &draft.next else {
                return None;
            };
            Some((name.as_str(), text.as_str()))
        })
    }

    /// Closes a group until people click its title.
    pub fn close(&mut self, title: &str) {
        self.closed.insert(title.into());
    }

    /// Keeps the text of an edit that could not be written, and shows why below its row.
    pub fn refused(&mut self, name: &str, why: String) {
        let draft = self.drafts.entry(name.into()).or_default();
        (draft.problem, draft.written) = (Some(why), None);
    }

    /// Whether people are changing something that is not written yet.
    pub fn is_writing(&self) -> bool {
        self.drafts.values().any(|draft| draft.next.is_some())
    }

    fn push(&mut self, row: &Row, change: Change) {
        let name = row.property.name.clone();
        self.edits.push(Edit { name, change });
    }

    fn parts(&self, row: &Row) -> Vec<String> {
        let draft = self.drafts.get(&row.property.name);
        let parts = draft.map(|draft| draft.parts.clone());
        parts
            .filter(|parts| !parts.is_empty())
            .unwrap_or_else(|| row.parts())
    }

    /// Forgets what was written once the map says it.
    fn follow(&mut self, ui: &Ui, row: &Row) {
        let name = &row.property.name;
        let Some(draft) = self.drafts.get_mut(name) else {
            return;
        };
        let Some((before, at)) = &draft.written else {
            return;
        };
        let left = at + PATIENCE - ui.input(|input| input.time);
        if before.as_deref() != row.value || left <= 0.0 {
            draft.written = None;
            if draft.next.is_none() {
                self.drafts.remove(name);
            }
        } else {
            repaint_in(ui, left);
        }
    }

    /// What someone typed or chose, which is not written yet.
    fn change(&mut self, row: &Row, parts: Vec<String>) {
        let draft = self.drafts.entry(row.property.name.clone()).or_default();
        draft.next = Some(next(row, &parts, draft.written.is_some()));
        (draft.parts, draft.problem, draft.due) = (parts, None, None);
    }

    /// The same for what changes several times until people are done.
    fn try_out(&mut self, ui: &Ui, row: &Row, parts: Vec<String>) {
        self.change(row, parts);
        let due = ui.input(|input| input.time) + REST;
        let Some(draft) = self.drafts.get_mut(&row.property.name) else {
            return;
        };
        draft.due = Some(due);
        let text = match &draft.next {
            Some(Next::Write(text)) => text.clone(),
            Some(Next::Nothing) if draft.is_tried => draft.parts.join(" "),
            _ => return,
        };
        draft.is_tried = true;
        self.push(row, Change::Try(text));
    }

    /// Something that is done with one click.
    fn choose(&mut self, ui: &Ui, row: &Row, text: String) {
        self.change(row, split(row.property, &text));
        self.write(ui, row);
    }

    fn reset(&mut self, ui: &Ui, row: &Row) {
        self.change(row, split(row.property, &written(&row.property.default)));
        if let Some(draft) = self.drafts.get_mut(&row.property.name) {
            draft.next = Some(Next::Reset);
        }
        self.write(ui, row);
    }

    /// People are done with a row.
    fn write(&mut self, ui: &Ui, row: &Row) {
        let name = &row.property.name;
        let Some(draft) = self.drafts.get_mut(name) else {
            return;
        };
        draft.due = None;
        // Again, because the map can say something else since then.
        let next = match draft.next.take() {
            Some(Next::Reset) => Next::Reset,
            None if draft.problem.is_none() => return,
            _ => next(row, &draft.parts, draft.written.is_some()),
        };
        let was_tried = std::mem::take(&mut draft.is_tried);
        let default = written(&row.property.default);
        let (change, shown) = match next {
            Next::Write(text) => (Change::Write(text.clone()), text),
            Next::Reset => (Change::Reset, default),
            Next::Nothing => {
                self.drafts.remove(name);
                return if was_tried {
                    self.push(row, Change::TakeBack);
                };
            }
            Next::Wrong(_, why) => {
                draft.problem = Some(why);
                return if was_tried {
                    self.push(row, Change::TakeBack);
                };
            }
        };
        let now = ui.input(|input| input.time);
        draft.parts = split(row.property, &shown);
        draft.problem = None;
        draft.written = Some((row.value.map(String::from), now));
        ui.ctx().request_repaint();
        self.push(row, change);
    }

    /// Takes back what was typed.
    fn cancel(&mut self, row: &Row) {
        let draft = self.drafts.remove(&row.property.name);
        if draft.is_some_and(|draft| draft.is_tried) {
            self.push(row, Change::TakeBack);
        }
        (self.held, self.rest) = (None, 0.0);
    }

    /// Runs after a row is drawn. Writes what is done.
    fn settle(&mut self, ui: &Ui, row: &Row, has_focus: bool) {
        let Some(draft) = self.drafts.get(&row.property.name) else {
            return;
        };
        if draft.next.is_none() {
            return;
        }
        if ui.input(|input| input.key_pressed(Key::Escape)) {
            return self.cancel(row);
        }
        let Some(due) = draft.due else {
            if !has_focus {
                self.write(ui, row);
            }
            return;
        };
        let (now, is_pressed) = ui.input(|input| (input.time, input.pointer.any_down()));
        if is_pressed || (has_focus && self.held.is_some()) {
            return;
        }
        if now < due {
            return repaint_in(ui, due - now);
        }
        // People may still write the other parts.
        if has_focus
            && matches!(draft.next, Some(Next::Wrong(..)))
            && let Some(draft) = self.drafts.get_mut(&row.property.name)
        {
            draft.due = None;
            return;
        }
        self.write(ui, row);
    }

    /// Changes one of the numbers of a row by some steps, or by parts of one.
    fn step(&mut self, ui: &Ui, row: &Row, part: usize, steps: f64) {
        let mut parts = self.parts(row);
        let number = match parts[part].trim() {
            "" => row.start(part),
            text => text.parse().ok(),
        };
        let Some(number) = number.filter(|number: &f64| number.is_finite()) else {
            return;
        };
        let by = step(row.property, row.value.unwrap_or_default());
        let new = stepped(row.property, number, by, steps).to_string();
        parts[part] = new;
        self.try_out(ui, row, parts);
    }

    /// Whole steps, out of a movement that can be less than that. The keys that are held
    /// make them larger or smaller.
    fn turn(&mut self, ui: &Ui, row: &Row, part: usize, steps: f64) {
        self.rest += steps;
        let whole = self.rest.trunc();
        self.rest -= whole;
        if whole != 0.0 {
            let factor = factor(ui.input(|input| input.modifiers));
            self.step(ui, row, part, whole * factor);
        }
    }
}

fn repaint_in(ui: &Ui, seconds: f64) {
    let wait = std::time::Duration::from_secs_f64(seconds.clamp(0.0, PATIENCE));
    ui.ctx().request_repaint_after(wait);
}

fn factor(modifiers: egui::Modifiers) -> f64 {
    match (modifiers.shift, modifiers.command) {
        (true, false) => 10.0,
        (false, true) => 0.1,
        _ => 1.0,
    }
}

/// What to do with these texts. If something was written just before, the row still has
/// the value from before that.
fn next(row: &Row, parts: &[String], is_row_old: bool) -> Next {
    let property = row.property;
    let before = row.parts();
    let is_same = |text: &str| !is_row_old && !row.is_mixed && text == before.join(" ");
    let text = parts.join(" ");
    if !matches!(property.default, Value::Number(_) | Value::Vector(_)) {
        return match is_same(&text) {
            true => Next::Nothing,
            false => Next::Write(text),
        };
    }
    if text.trim().is_empty() && !row.is_required {
        let has_value = row.value.is_some() || row.is_mixed || is_row_old;
        return if has_value {
            Next::Reset
        } else {
            Next::Nothing
        };
    }
    let is_empty = |part: &String| part.trim().is_empty();
    let has_some = row.is_mixed && !parts.iter().all(is_empty);
    if parts.iter().any(is_empty) && !has_some {
        let why = match parts.len() {
            1 => "Write a number.",
            _ => "Write all three numbers.",
        };
        return Next::Wrong(text, why.into());
    }
    // What is already outside of the limits may stay there.
    let parts = parts.iter().zip(&before).map(|(part, before)| {
        let part = part.trim();
        match part.parse::<f64>() {
            _ if part.is_empty() => KEPT.into(),
            Ok(number) if part != before.trim() && number.is_finite() => {
                let near = within(property, number);
                if near == number {
                    part.into()
                } else {
                    near.to_string()
                }
            }
            _ => part.to_string(),
        }
    });
    let text = parts.collect::<Vec<_>>().join(" ");
    if is_same(&text) {
        return Next::Nothing;
    }
    match property.value(&text.replace(KEPT, "0")) {
        Ok(_) => Next::Write(text),
        Err(why) => Next::Wrong(text, why.to_string()),
    }
}
