// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Selects shapes, moves them, resizes and deletes them.

use crate::aim::{Hit, Surface, box_edges, brushes, edges, hits};
use crate::line::ShapeLine;
use crate::{COLOR, Shared, edit};
use editor_api::egui::Ui;
use editor_api::{Action, At, Line, Mouse, Open, Request, Tool};
use glam::Vec3;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

pub struct SelectTool {
    shared: Rc<RefCell<Shared>>,
    selected: Option<Selected>,
    grab: Option<Grab>,
}

/// A line of a map, in one version of it.
struct Selected {
    folder: String,
    map_name: String,
    revision: String,
    line_count: usize,
    line: usize,
    /// What it says, or will say after the change that was asked for.
    text: String,
}

impl Selected {
    fn new(open: &Open, line: usize) -> Self {
        let text = open.text.lines().nth(line - 1).unwrap_or_default();
        Self {
            folder: open.folder.into(),
            map_name: open.map_name.into(),
            revision: open.revision.into(),
            line_count: open.text.lines().count(),
            line,
            text: text.into(),
        }
    }

    /// Finds it in the newest version, with its number and text. None if it is gone.
    fn find<'a>(&self, open: &Open<'a>) -> Option<(usize, &'a str)> {
        if (open.folder, open.map_name) != (&self.folder, &self.map_name) {
            return None;
        }
        let mut lines = open.text.lines().enumerate().map(|(i, text)| (i + 1, text));
        if open.revision == self.revision {
            return lines.nth(self.line - 1);
        }
        let same = lines.clone().filter(|(_, text)| *text == self.text);
        let moved = same.min_by_key(|(line, _)| line.abs_diff(self.line));
        // Or someone changed it in its place, such as with undo.
        let is_in_place = lines.clone().count() == self.line_count;
        let found = match moved {
            None if is_in_place => lines.nth(self.line - 1),
            moved => moved,
        }?;
        let is_shape = brushes(open.map?).any(|brush| brush.line == Some(found.0));
        is_shape.then_some(found)
    }
}

/// While the button is held.
struct Grab {
    surface: Surface,
    from: Vec3,
    to: Vec3,
    /// Which sides of its box the mouse holds on each axis: -1 for the lower one, 1
    /// for the upper one. If it is 0 on all, the whole shape moves.
    sides: Vec3,
    /// How far the mouse has to go before this is no click any more.
    reach: f32,
    is_drag: bool,
    /// Whether the shape was selected before.
    again: bool,
}

/// What dragging makes of a shape.
enum Change {
    Move(Vec3),
    Resize(Vec3, Vec3),
}

impl Grab {
    fn new(mouse: &Mouse, hit: &Hit, shape: Option<&ShapeLine>) -> Option<Self> {
        let (surface, reach) = match mouse.at {
            At::Flat { along, .. } => {
                let (axis, height) = (along, 0.0);
                (Surface { axis, height }, mouse.reach)
            }
            At::Ray { .. } => (hit.surface(), mouse.reach * hit.distance),
        };
        let from = surface.point(mouse.at)?;
        let mut sides = Vec3::ZERO;
        // Only what is selected already shows its sides.
        if let Some((min, max)) = shape.and_then(ShapeLine::bounds) {
            // The middle stays free to move it.
            let reach = ((max - min) / 4.0).min(Vec3::splat(reach));
            sides = Vec3::select(from.cmpgt(max - reach), Vec3::ONE, sides);
            sides = Vec3::select(from.cmplt(min + reach), Vec3::NEG_ONE, sides);
            sides[surface.axis] = 0.0;
        }
        Some(Self {
            surface,
            from,
            to: from,
            sides,
            reach,
            is_drag: false,
            again: shape.is_some(),
        })
    }

    fn change(&self, shape: &ShapeLine, shared: &Shared) -> Change {
        let way = self.to - self.from;
        let bounds = shape.bounds().filter(|_| self.sides != Vec3::ZERO);
        let Some((mut min, mut max)) = bounds else {
            return Change::Move(shared.snap(way));
        };
        // It never gets thinner than that, or turned inside out.
        let thin = (max - min).min(Vec3::splat(shared.grid));
        let low = shared.snap(min + way).min(max - thin);
        let high = shared.snap(max + way).max(min + thin);
        min = Vec3::select(self.sides.cmplt(Vec3::ZERO), low, min);
        max = Vec3::select(self.sides.cmpgt(Vec3::ZERO), high, max);
        Change::Resize(min, max)
    }
}

impl SelectTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self {
            shared,
            selected: None,
            grab: None,
        }
    }

    fn found<'a>(&self, open: &Open<'a>) -> Option<(usize, &'a str)> {
        self.selected.as_ref()?.find(open)
    }

    /// The selected shape, unless someone else changed it since the button was pressed.
    fn held<'a>(&self, text: &'a str) -> Option<ShapeLine<'a>> {
        let is_same = self.selected.as_ref()?.text == text;
        is_same.then(|| ShapeLine::new(text))?
    }

    fn finish(&mut self, open: &Open, grab: &Grab) -> Option<Request> {
        // The newest version, also if someone else changed the map meanwhile.
        let (line, old) = self.found(open)?;
        let shape = self.held(old)?;
        let mut shared = self.shared.borrow_mut();
        let new = match grab.change(&shape, &shared) {
            Change::Move(by) => shape.moved(by),
            Change::Resize(min, max) => shape.resized(min, max),
        };
        if new == old {
            return None;
        }
        if let Some(bounds) = ShapeLine::new(&new)?.bounds() {
            shared.last = bounds;
        }
        let mut selected = Selected::new(open, line);
        selected.text.clone_from(&new);
        self.selected = Some(selected);
        let change = json!({ "line": line, "remove": 1, "insert": [new] });
        Some(edit(open, change))
    }
}

impl Tool for SelectTool {
    fn name(&self) -> &str {
        "Select"
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        let Some(map) = open.map else {
            return;
        };
        match mouse.action {
            Action::Move => {}
            Action::Press => {
                let old = self.found(open);
                let hits = hits(map, mouse);
                let again = hits
                    .iter()
                    .find(|hit| Some(hit.line) == old.map(|(line, _)| line));
                let shape = again.and(old).and_then(|(_, text)| ShapeLine::new(text));
                let hit = again.or(hits.first());
                self.grab = hit.and_then(|hit| Grab::new(mouse, hit, shape.as_ref()));
                self.selected = hit.map(|hit| Selected::new(open, hit.line));
            }
            Action::Drag => {
                if let Some(grab) = &mut self.grab
                    && let Some(point) = grab.surface.point(mouse.at)
                {
                    grab.to = point;
                    grab.is_drag |= grab.from.distance(point) > grab.reach;
                }
            }
            Action::Release => {
                let Some(grab) = self.grab.take() else {
                    return;
                };
                if grab.is_drag {
                    requests.extend(self.finish(open, &grab));
                } else if grab.again {
                    let hits = hits(map, mouse);
                    let old = self.found(open).map(|(line, _)| line);
                    let old = hits.iter().position(|hit| Some(hit.line) == old);
                    let next = old.map_or(0, |i| (i + 1) % hits.len());
                    self.selected = hits.get(next).map(|hit| Selected::new(open, hit.line));
                }
            }
        }
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let (Some(map), Some((line, text))) = (open.map, self.found(open)) else {
            return;
        };
        let mut add = |ends| lines.push(Line { ends, color: COLOR });
        let grab = self.grab.as_ref().filter(|grab| grab.is_drag);
        let change = grab.zip(self.held(text));
        let by = match change.map(|(grab, shape)| grab.change(&shape, &self.shared.borrow())) {
            Some(Change::Resize(min, max)) => return box_edges((min, max)).for_each(add),
            Some(Change::Move(by)) => by,
            None => Vec3::ZERO,
        };
        let same = brushes(map).filter(|brush| brush.line == Some(line));
        let edges = same.flat_map(edges);
        // What can be dragged to resize it, which is more than a round shape has.
        let sides = ShapeLine::new(text).and_then(|shape| shape.bounds());
        let edges = edges.chain(sides.into_iter().flat_map(box_edges));
        edges.for_each(|ends| add(ends.map(|p| p + by)));
    }

    fn options(&mut self, ui: &mut Ui, open: &Open) {
        self.shared.borrow_mut().choose_grid(ui);
        ui.separator();
        match self.found(open) {
            Some((line, _)) => ui.weak(format!("Line {line} of the map. Delete removes it.")),
            None => ui.weak("Click a shape to select it."),
        };
    }

    fn delete(&mut self, open: &Open, requests: &mut Vec<Request>) {
        if let Some((line, _)) = self.found(open) {
            requests.push(edit(open, json!({ "line": line, "remove": 1 })));
        }
        (self.selected, self.grab) = (None, None);
    }
}
