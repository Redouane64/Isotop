// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is selected, also after the map has changed. All tools of this crate share it.

use crate::aim::brushes;
use crate::change::with_shapes;
use crate::group::{bounds, copies, with_paths};
use crate::line::{ShapeLine, without_comment};
use crate::owner::{NewLines, Owner, moved_to};
use crate::path::with_followers;
use crate::{Shared, edit, edits};
use editor_api::{Open, Request, marks};
use glam::Vec3;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// A line of a map, in one version of it.
pub struct Selected {
    folder: String,
    map_name: String,
    revision: String,
    /// The whole map, in that version.
    map_text: Rc<str>,
    line: usize,
    /// What it says, or will say after the change that was asked for.
    text: String,
    /// Someone else changed it since it was selected.
    is_changed: bool,
}

impl Selected {
    fn new(open: &Open, map_text: Rc<str>, line: usize) -> Self {
        let text = map_text.lines().nth(line - 1).unwrap_or_default();
        Self {
            folder: open.folder.into(),
            map_name: open.map_name.into(),
            revision: open.revision.into(),
            line,
            text: text.into(),
            is_changed: false,
            map_text,
        }
    }

    /// Goes on from the newest version, so that later changes elsewhere can't lose it.
    fn follow(&mut self, open: &Open, map_text: &Rc<str>) {
        if let Some((line, text)) = self.find(open) {
            self.is_changed |= text != self.text;
            (self.line, self.text) = (line, text.into());
            self.revision = open.revision.into();
            self.map_text = map_text.clone();
        }
    }

    /// Finds it in the newest version, with its number and text. None if it is gone.
    pub fn find<'a>(&self, open: &Open<'a>) -> Option<(usize, &'a str)> {
        if (open.folder, open.map_name) != (&self.folder, &self.map_name) {
            return None;
        }
        let mut lines = open.text.lines().enumerate().map(|(i, text)| (i + 1, text));
        if open.revision == self.revision {
            return lines.nth(self.line - 1);
        }
        let old = self.map_text.lines();
        let is_in_place = lines.clone().count() == old.clone().count();
        let is_other = |((i, new), old): ((usize, &str), &str)| i != self.line && new != old;
        // Then another one that says the same is not it.
        let is_alone = is_in_place && !lines.clone().zip(old).any(is_other);
        let same = lines.clone();
        let same =
            same.filter(|(line, text)| *text == self.text && (!is_alone || *line == self.line));
        let moved = same.min_by_key(|(line, _)| line.abs_diff(self.line));
        // Or someone changed it in its place, such as with undo.
        let found = match moved {
            None if is_in_place => lines
                .nth(self.line - 1)
                .filter(|(_, text)| !self.was_elsewhere(text))?,
            moved => moved?,
        };
        let (map, line) = (open.map?, Some(found.0));
        let is_there = brushes(map).any(|brush| brush.line == line)
            || map.volumes.iter().any(|volume| volume.line == line)
            || map.models.iter().any(|model| model.line == line)
            || map.sprites.iter().any(|sprite| sprite.line == line)
            || map.marks.iter().any(|mark| mark.line == line)
            // Also those that have shapes or no place.
            || map.entities.iter().any(|entity| entity.line == line)
            || marks(map).iter().any(|mark| mark.line == line);
        is_there.then_some(found)
    }

    /// Whether another line said this. It can now be where this one was.
    fn was_elsewhere(&self, text: &str) -> bool {
        let mut old = self.map_text.lines();
        old.clone().nth(self.line - 1) != Some(text) && old.any(|line| line == text)
    }

    /// The same, unless someone else changed the shape since it was selected.
    pub fn held<'a>(&self, open: &Open<'a>) -> Option<(usize, ShapeLine<'a>)> {
        let found = self.find(open).filter(|_| !self.is_changed);
        let (line, text) = found.filter(|(_, text)| *text == self.text)?;
        Some((line, ShapeLine::new(text)?))
    }
}

impl Shared {
    /// What was selected last.
    pub fn found<'a>(&self, open: &Open<'a>) -> Option<(usize, &'a str)> {
        self.selected.iter().rev().find_map(|s| s.find(open))
    }

    /// The same, unless someone else changed it since.
    pub fn held<'a>(&self, open: &Open<'a>) -> Option<(usize, ShapeLine<'a>)> {
        self.selected.last()?.held(open)
    }

    /// Runs for every frame, and does something once for each version of the map.
    pub fn follow(&mut self, open: &Open) {
        if self.selected.iter().any(|s| s.revision != open.revision) {
            let text: Rc<str> = open.text.into();
            self.selected.iter_mut().for_each(|s| s.follow(open, &text));
        }
    }

    /// Everything that is selected, with its line in the newest version.
    pub fn all_found<'a>(&self, open: &Open<'a>) -> BTreeMap<usize, &'a str> {
        self.selected.iter().filter_map(|s| s.find(open)).collect()
    }

    pub fn select(&mut self, lines: impl IntoIterator<Item = usize>, open: &Open) {
        let text: Rc<str> = open.text.into();
        let lines = lines.into_iter();
        let selected = lines.map(|line| Selected::new(open, text.clone(), line));
        self.selected = selected.collect();
        self.side = None;
    }

    /// Selects one more line, or no longer selects it.
    pub fn toggle(&mut self, line: usize, open: &Open) {
        let mut lines = self.all_found(open);
        let was_selected = lines.remove(&line).is_some();
        let new = (!was_selected).then_some(line);
        self.select(lines.into_keys().chain(new), open);
    }

    /// Adds everything with the same texture as the one that was selected last.
    pub fn add_same_texture(&mut self, open: &Open) {
        let (Some(map), Some((last, text))) = (open.map, self.found(open)) else {
            return;
        };
        let texture = |text| ShapeLine::new(text)?.texture();
        let wanted = texture(text);
        let all: Vec<&str> = open.text.lines().collect();
        let mut lines: BTreeSet<usize> = brushes(map).filter_map(|brush| brush.line).collect();
        lines.extend(map.volumes.iter().filter_map(|volume| volume.line));
        lines.retain(|line| texture(all[line - 1]) == wanted);
        lines.extend(self.all_found(open).into_keys());
        lines.remove(&last);
        self.select(lines.into_iter().chain([last]), open);
    }

    /// Selects the first of the lines that a click is on, or the one after that which
    /// was selected already.
    pub fn select_next(&mut self, lines: impl Iterator<Item = usize>, open: &Open) {
        let lines: Vec<usize> = lines.collect();
        let old = self.found(open).map(|(line, _)| line);
        let old = lines.iter().position(|line| Some(*line) == old);
        let next = old.map_or(0, |i| (i + 1) % lines.len());
        self.select(lines.get(next).copied(), open);
    }

    /// Puts other lines in the place of a shape, and selects the first of them.
    pub fn replace(&mut self, open: &Open, line: usize, new: &[String]) -> Request {
        self.select([line], open);
        self.selected[0].text.clone_from(&new[0]);
        edit(open, json!({ "line": line, "remove": 1, "insert": new }))
    }

    /// Writes what these lines say now. The selection stays as it is, in its order.
    pub fn write(&mut self, open: &Open, new: BTreeMap<usize, String>) -> Request {
        let found = self.selected.iter().filter_map(|s| s.find(open));
        let lines: Vec<usize> = found.map(|(line, _)| line).collect();
        self.select(lines, open);
        for selected in &mut self.selected {
            if let Some(text) = new.get(&selected.line) {
                selected.text.clone_from(text);
            }
        }
        let changes = new.into_iter();
        let changes =
            changes.map(|(line, text)| json!({ "line": line, "remove": 1, "insert": [text] }));
        edits(open, changes.collect())
    }

    /// Gives shapes to an entity or back to the world, and selects them.
    pub fn give(
        &mut self,
        open: &Open,
        shapes: &BTreeMap<usize, &str>,
        to: &Owner,
    ) -> Option<Request> {
        let new = moved_to((open.map?, open.entity_types), shapes, to, None)?;
        Some(self.write_made(open, shapes, new))
    }

    /// Selects shapes that got another owner, with what they say then, and writes the lines
    /// in their place.
    pub fn write_made(
        &mut self,
        open: &Open,
        shapes: &BTreeMap<usize, &str>,
        (texts, new): (Vec<String>, NewLines),
    ) -> Request {
        self.select(shapes.keys().copied(), open);
        for (selected, text) in self.selected.iter_mut().zip(texts) {
            selected.text = text;
        }
        let changes = new.into_iter();
        let changes =
            changes.map(|(line, new)| json!({ "line": line, "remove": 1, "insert": new }));
        edits(open, changes.collect())
    }

    /// Puts a copy beside everything that is selected, and selects that instead.
    pub fn copy(&mut self, open: &Open) -> Option<Request> {
        let map = open.map?;
        let chosen: BTreeSet<usize> = self.all_found(open).into_keys().collect();
        let all = with_followers(map, &with_shapes(map, &chosen));
        let (min, max) = bounds(map, &all)?;
        let lines: Vec<usize> = with_paths(map, &all).into_iter().collect();
        // Without what the computer can't write exactly, such as 0.1.
        let steps = ((max.x - min.x) / self.grid - 0.001).ceil().max(1.0);
        let by = Vec3::X * steps * self.grid;
        let new = copies(&lines, (map, open.text), by, map, open.entity_types);
        let new = new.iter().map(|line| without_comment(line).trim_end());
        let new: Vec<String> = new.map(String::from).collect();
        let change = json!({ "line": lines.last()? + 1, "insert": new });
        self.select(lines, open);
        for (selected, text) in self.selected.iter_mut().zip(new) {
            selected.text = text;
        }
        // The shapes of a whole entity belong to its copy.
        self.selected.retain(|s| chosen.contains(&s.line));
        Some(edit(open, change))
    }
}
