// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Selects shapes, moves them, resizes, copies, turns, hollows and deletes them. What
//! has only a mark, such as a light, can be moved and deleted.

use crate::aim::{Surface, Target, box_edges, brushes, edges, targets};
use crate::line::ShapeLine;
use crate::split::hollowed;
use crate::{COLOR, Shared, edit};
use editor_api::egui::{Button, Ui};
use editor_api::{Action, At, Line, Mouse, Open, Request, Tool, marks};
use glam::Vec3;
use map_api::{Brush, Map};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

pub struct SelectTool {
    shared: Rc<RefCell<Shared>>,
    grab: Option<Grab>,
}

/// A line of a map, in one version of it.
pub struct Selected {
    folder: String,
    map_name: String,
    revision: String,
    line_count: usize,
    line: usize,
    /// What it says, or will say after the change that was asked for.
    text: String,
}

impl Selected {
    pub fn new(open: &Open, line: usize) -> Self {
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
    pub fn find<'a>(&self, open: &Open<'a>) -> Option<(usize, &'a str)> {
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
        let (map, line) = (open.map?, Some(found.0));
        let is_there = brushes(map).any(|brush| brush.line == line)
            || marks(map).iter().any(|mark| mark.line == line);
        is_there.then_some(found)
    }

    /// The same, unless someone else changed the shape since it was selected.
    pub fn held<'a>(&self, open: &Open<'a>) -> Option<(usize, ShapeLine<'a>)> {
        let (line, text) = self.find(open).filter(|(_, text)| *text == self.text)?;
        Some((line, ShapeLine::new(text)?))
    }
}

impl Shared {
    pub fn found<'a>(&self, open: &Open<'a>) -> Option<(usize, &'a str)> {
        self.selected.as_ref()?.find(open)
    }

    /// Selects the first of the lines that a click is on, or the one after that which
    /// was selected already.
    pub fn select_next(&mut self, lines: impl Iterator<Item = usize>, open: &Open) {
        let lines: Vec<usize> = lines.collect();
        let old = self.found(open).map(|(line, _)| line);
        let old = lines.iter().position(|line| Some(*line) == old);
        let next = old.map_or(0, |i| (i + 1) % lines.len());
        self.selected = lines.get(next).map(|line| Selected::new(open, *line));
    }

    /// Puts other lines in the place of a shape, and selects the first of them.
    pub fn replace(&mut self, open: &Open, line: usize, new: &[String]) -> Request {
        let mut selected = Selected::new(open, line);
        selected.text.clone_from(&new[0]);
        self.selected = Some(selected);
        edit(open, json!({ "line": line, "remove": 1, "insert": new }))
    }

    /// Puts a copy beside a shape, and selects it.
    fn copy(&mut self, open: &Open, line: usize, shape: &ShapeLine) -> Option<Request> {
        let same = brushes(open.map?).filter(|brush| brush.line == Some(line));
        let bounds = same.map(Brush::bounds);
        let (min, max) = bounds.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        // Without what the computer can't write exactly, such as 0.1.
        let steps = ((max.x - min.x) / self.grid - 0.001).ceil();
        let copy = shape.moved(Vec3::X * steps * self.grid);
        let copy = ShapeLine::new(&copy)?.without_comment().to_owned();
        let change = json!({ "line": line + 1, "insert": [copy] });
        let mut selected = Selected::new(open, line);
        selected.text = copy;
        self.selected = Some(selected);
        Some(edit(open, change))
    }
}

/// How far the box around a mark without a size goes, in metres.
const AROUND: f32 = 0.2;

/// The edges of a shape and of its box, which is what can be dragged to resize it.
/// A mark gets a box around it.
pub fn outline<'a>(
    map: &'a Map,
    (line, text): (usize, &str),
) -> impl Iterator<Item = [Vec3; 2]> + use<'a> {
    let same = brushes(map).filter(move |brush| brush.line == Some(line));
    let sides = ShapeLine::new(text).and_then(|shape| shape.bounds());
    let sides = sides.into_iter().flat_map(box_edges);
    let marks = marks(map).into_iter();
    let marks = marks.filter(move |mark| mark.line == Some(line));
    let around = marks.flat_map(|mark| {
        let (min, max) = mark.bounds;
        let size = if min == max { AROUND } else { 0.0 };
        box_edges((min - size, max + size))
    });
    same.flat_map(edges).chain(sides).chain(around)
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
    fn new(mouse: &Mouse, hit: &Target, shape: Option<&ShapeLine>) -> Option<Self> {
        let (surface, reach) = match mouse.at {
            At::Flat { along, .. } => {
                let (axis, height) = (along, 0.0);
                (Surface { axis, height }, mouse.reach)
            }
            At::Ray { .. } => (hit.surface, mouse.reach * hit.distance),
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
        Self { shared, grab: None }
    }

    fn finish(&mut self, open: &Open, grab: &Grab) -> Option<Request> {
        // The newest version, also if someone else changed the map meanwhile.
        let mut shared = self.shared.borrow_mut();
        let (line, shape) = shared.selected.as_ref()?.held(open)?;
        let new = match grab.change(&shape, &shared) {
            Change::Move(by) => shape.moved(by),
            Change::Resize(min, max) => shape.resized(min, max),
        };
        if new == shape.text {
            return None;
        }
        if let Some(bounds) = ShapeLine::new(&new)?.bounds() {
            shared.last = bounds;
        }
        Some(shared.replace(open, line, &[new]))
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
                let mut shared = self.shared.borrow_mut();
                let old = shared.found(open);
                let hits = targets(map, mouse);
                let again = hits
                    .iter()
                    .find(|hit| Some(hit.line) == old.map(|(line, _)| line));
                let shape = again.and(old).and_then(|(_, text)| ShapeLine::new(text));
                let hit = again.or(hits.first());
                self.grab = hit.and_then(|hit| Grab::new(mouse, hit, shape.as_ref()));
                shared.selected = hit.map(|hit| Selected::new(open, hit.line));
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
                    let lines = targets(map, mouse).into_iter().map(|hit| hit.line);
                    self.shared.borrow_mut().select_next(lines, open);
                }
            }
        }
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let shared = self.shared.borrow();
        let (Some(map), Some(found)) = (open.map, shared.found(open)) else {
            return;
        };
        let mut add = |ends| lines.push(Line { ends, color: COLOR });
        let grab = self.grab.as_ref().filter(|grab| grab.is_drag);
        let held = shared.selected.as_ref().and_then(|s| s.held(open));
        let by = match grab
            .zip(held)
            .map(|(grab, (_, shape))| grab.change(&shape, &shared))
        {
            Some(Change::Resize(min, max)) => return box_edges((min, max)).for_each(add),
            Some(Change::Move(by)) => by,
            None => Vec3::ZERO,
        };
        outline(map, found).for_each(|ends| add(ends.map(|p| p + by)));
    }

    fn options(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        let mut shared = self.shared.borrow_mut();
        shared.choose_grid(ui);
        ui.separator();
        let found = shared.found(open);
        let shape = found.and_then(|(line, text)| Some((line, ShapeLine::new(text)?)));
        let Some((line, shape)) = shape else {
            ui.weak("Click something to select it.");
            return;
        };
        let where_it_is = format!("Line {line} of the map. Delete removes it.");
        if ["light", "spawn", "entity"].contains(&shape.kind) {
            ui.weak(where_it_is);
            return;
        }
        if ui.button("Copy").clicked() {
            requests.extend(shared.copy(open, line, &shape));
        }
        for (name, to_left) in [("Turn left", true), ("Turn right", false)] {
            let button = ui.button(name);
            let button = button.on_hover_text("By 90 degrees, seen from above");
            if button.clicked()
                && let Some(new) = shape.turned(to_left, shared.grid)
            {
                requests.push(shared.replace(open, line, &[new]));
            }
        }
        let room = hollowed(&shape, shared.grid);
        let button = ui.add_enabled(room.is_ok(), Button::new("Hollow"));
        let button = button.on_hover_text("Makes a room, with walls as thick as the grid");
        match room {
            Ok(room) if button.clicked() => requests.push(shared.replace(open, line, &room)),
            Ok(_) => {}
            Err(why) => drop(button.on_disabled_hover_text(why)),
        }
        ui.weak(where_it_is);
    }

    fn delete(&mut self, open: &Open, requests: &mut Vec<Request>) {
        let mut shared = self.shared.borrow_mut();
        if let Some((line, _)) = shared.found(open) {
            requests.push(edit(open, json!({ "line": line, "remove": 1 })));
        }
        (shared.selected, self.grab) = (None, None);
    }

    fn selected(&self, open: &Open) -> Option<usize> {
        self.shared.borrow().found(open).map(|(line, _)| line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::EntityTypes;

    const MAP: &str = "isotope-map 1\nspawn at 1 1 0\n\
        box min 0 0 -1 max 8 8 0 texture a\nbox min 2 0 0 max 3 8 4 texture a\n\
        light at 5 1 1.5 radius 4 # lamp\nlight at 5 1 3 radius 4\n\
        entity trigger min \"4 4 0\" max \"6 6 1\"\n\
        entity door name gate origin \"7 7 1\"\nbox min 6 7 0 max 7 8 2 texture a entity gate\n";

    /// Runs `act` with the map that `text` is.
    fn with<T>(text: &str, act: impl FnOnce(&Open) -> T) -> T {
        let map = map_text::parse(text.as_bytes()).unwrap();
        act(&Open {
            folder: "game",
            map_name: "maps/start.map",
            map: Some(&map),
            text,
            revision: text,
            entity_types: &EntityTypes::default(),
        })
    }

    fn tool() -> SelectTool {
        SelectTool::new(Rc::default())
    }

    /// Returns the edits that the tool asks for.
    fn drag(tool: &mut SelectTool, open: &Open, from: At, to: At) -> Vec<serde_json::Value> {
        let mut requests = Vec::new();
        for (action, at) in [
            (Action::Press, from),
            (Action::Drag, to),
            (Action::Release, to),
        ] {
            let reach = 0.01;
            tool.mouse(&Mouse { action, at, reach }, open, &mut requests);
        }
        let edits = requests.into_iter().map(|r| r.input["edits"][0].clone());
        edits.collect()
    }

    fn above(x: f32, y: f32) -> At {
        let point = Vec3::new(x, y, 0.0);
        At::Flat { point, along: 2 }
    }

    /// From one place in the 3D view to another.
    fn ray(from: [f32; 3], to: [f32; 3]) -> At {
        let (from, to) = (Vec3::from(from), Vec3::from(to));
        let direction = (to - from).normalize();
        At::Ray { from, direction }
    }

    #[test]
    fn clicks_reach_marks_first_and_then_what_is_under_them() {
        with(MAP, |open| {
            let mut tool = tool();
            let mut click = |at| {
                assert_eq!(drag(&mut tool, open, at, at), [] as [serde_json::Value; 0]);
                tool.selected(open)
            };
            let lines = [5, 6, 3, 5].map(Some);
            assert_eq!([(); 4].map(|()| click(above(5.0, 1.005))), lines);
            assert_eq!(click(above(5.0, 1.1)), Some(3), "beside the mark");
            assert_eq!(click(above(5.0, 5.0)), Some(7), "the middle of an area");
            // An entity with shapes has no mark.
            assert_eq!(click(above(7.0, 7.0)), Some(9));
            // Also through a wall, but not behind the eye.
            assert_eq!(click(ray([1.0, 1.0, 1.5], [5.0, 1.0, 1.5])), Some(5));
            assert_eq!(click(ray([1.0, 1.0, 1.5], [-3.0, 1.0, 1.5])), None);
        });
    }

    #[test]
    fn a_mark_moves_by_whole_steps_in_its_line() {
        with(MAP, |open| {
            let drag = |from, to| drag(&mut tool(), open, from, to);
            let moved =
                |line: usize, text: &str| json!({ "line": line, "remove": 1, "insert": [text] });
            let light = drag(above(5.0, 1.0), above(6.1, 0.4));
            assert_eq!(light, [moved(5, "light at 6 0.5 1.5 radius 4 # lamp")]);
            let area = drag(above(5.0, 5.0), above(4.0, 5.0));
            let there = "entity trigger min \"3 4 0\" max \"5 6 1\"";
            assert_eq!(area, [moved(7, there)]);
            // Along the ground from above, and upright from the side.
            let eye = [1.0, 0.0, 2.0];
            let start = drag(ray(eye, [1.0, 1.0, 0.0]), ray(eye, [0.0, 2.0, 0.0]));
            assert_eq!(start, [moved(2, "spawn at 0 2 0")]);
            let eye = [5.0, -3.0, 1.5];
            let light = drag(ray(eye, [5.0, 1.0, 1.5]), ray(eye, [4.0, 1.0, 2.0]));
            assert_eq!(light, [moved(5, "light at 4 1 2 radius 4 # lamp")]);
        });
    }

    #[test]
    fn a_mark_stays_selected_while_others_change_the_map() {
        let mut tool = tool();
        with(MAP, |open| {
            drag(&mut tool, open, above(1.0, 1.0), above(1.0, 1.0))
        });
        let later = MAP.replace("spawn", "# where players start\nspawn");
        with(&later, |open| {
            assert_eq!(tool.selected(open), Some(3));
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            assert_eq!(
                requests[0].input["edits"],
                json!([{ "line": 3, "remove": 1 }])
            );
            assert_eq!(tool.selected(open), None);
        });
    }
}
