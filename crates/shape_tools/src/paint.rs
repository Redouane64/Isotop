// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Gives shapes, single sides of them, or water another texture, and lines it up.

use crate::aim::{Hit, box_edges, brushes, edges, face_edges, hits_with_everything};
use crate::line::{ShapeLine, number};
use crate::volume::is_volume;
use crate::{COLOR, GROUP, PALE, Shared};
use editor_api::egui::{Button, DragValue, Ui};
use editor_api::{Action, Icon, Line, Mouse, Open, Request, Ribbon, Tool, rows};
use glam::Vec3;
use map_api::{Face, MAX_COORDINATE, Map};
use std::cell::{Cell, RefCell};
use std::ops::RangeInclusive;
use std::rc::Rc;

pub struct PaintTool {
    shared: Rc<RefCell<Shared>>,
    is_whole: bool,
    /// Where the pointer was last.
    mouse: Option<Mouse>,
    /// What the numbers in the options belong to: a line, and the name of a side.
    owner: Option<(usize, Option<String>)>,
    /// The number of it that the mouse is dragging, and what it is by now.
    dragged: Option<(Number, f64)>,
    /// Why the last click changed nothing, and with which texture.
    refusal: Option<(&'static str, String)>,
}

/// What the numbers belong to.
struct Target<'a> {
    line: usize,
    shape: ShapeLine<'a>,
    /// None for the whole shape.
    side: Option<(&'a str, &'a Face)>,
}

/// What people can change about how a texture lies.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Number {
    Size,
    /// Across, and then down.
    Shift(usize),
}

impl PaintTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self {
            shared,
            is_whole: false,
            mouse: None,
            owner: None,
            dragged: None,
            refusal: None,
        }
    }

    /// The side that a click paints. None for the whole shape, also of those whose
    /// sides can't have a texture of their own.
    fn side<'a>(&self, hit: &'a Hit) -> Option<&'a str> {
        let side = hit.face.as_ref()?.side.as_deref();
        side.filter(|_| !self.is_whole)
    }

    /// None if no shape with a texture is selected.
    fn target<'a>(&self, open: &Open<'a>) -> Option<Target<'a>> {
        let shared = self.shared.borrow();
        let (line, text) = shared.found(open)?;
        let shape = ShapeLine::new(text).filter(|shape| shape.texture().is_some())?;
        let way = shared.side.filter(|_| !self.is_whole);
        let side = way.zip(open.map).and_then(|(way, map)| {
            // By its direction, because its name can change with the text.
            let same = brushes(map).filter(|brush| brush.line == Some(line));
            let faces = same.flat_map(|brush| brush.faces());
            let named = faces.filter_map(|face| Some((face.side.as_deref()?, face)));
            let near = named.map(|side| (side.1.plane.normal.dot(way), side));
            let nearest = near.max_by(|a, b| a.0.total_cmp(&b.0));
            nearest
                .filter(|(cos, _)| *cos > 0.999)
                .map(|(_, side)| side)
        });
        Some(Target { line, shape, side })
    }

    /// The same side stays the one to line up.
    fn replace(&self, open: &Open, line: usize, new: String) -> Request {
        let mut shared = self.shared.borrow_mut();
        let side = shared.side;
        let request = shared.replace(open, line, &[new]);
        shared.side = side;
        request
    }

    /// Paints what is under the pointer, or with Shift only takes over its texture.
    /// Either way, that is the one to line up from now on.
    fn press(&mut self, map: &Map, mouse: &Mouse, open: &Open) -> Option<Request> {
        let hits = hits_with_everything(map, mouse);
        let mut shared = self.shared.borrow_mut();
        let first = hits.first();
        let Some((hit, face)) = first.and_then(|hit| Some((hit, hit.face.as_ref()?))) else {
            let why = match first {
                Some(_) => "A model gets its look from its file. Click a shape.",
                None => "Nothing is there. Click a shape.",
            };
            self.refusal = Some((why, shared.texture.get()));
            return None;
        };
        self.refusal = None;
        shared.select([hit.line], open);
        shared.side = face.side.as_ref().map(|_| hit.normal);
        if mouse.has_shift {
            let texture = &map.textures[face.paint.texture];
            shared.texture.set(texture);
            return None;
        }
        let (line, shape) = shared.held(open)?;
        let new = shape.painted(self.side(hit), &shared.texture.get())?;
        if new == shape.text {
            let why = "It has this texture already. Choose another one at the top.";
            self.refusal = Some((why, shared.texture.get()));
            return None;
        }
        drop(shared);
        Some(self.replace(open, line, new))
    }

    /// Returns the new number once the mouse lets go of it, or it was written. While
    /// the texture fits, the field says that instead of the old one.
    fn number(
        &mut self,
        ui: &mut Ui,
        number: Number,
        old: f64,
        does_fit: bool,
        range: RangeInclusive<f64>,
        hint: &str,
    ) -> Option<f64> {
        let dragged = self.dragged.filter(|(other, _)| *other == number);
        let mut value = dragged.map_or(old, |(_, value)| value);
        let is_written = Cell::new(false);
        let mut field = DragValue::new(&mut value)
            .range(range)
            .clamp_existing_to_range(false)
            .speed(0.01)
            // As many as `line::number` writes.
            .max_decimals(6)
            .update_while_editing(false);
        if does_fit && dragged.is_none() {
            let parsed = |text: &str| {
                let number = text.trim().parse().ok().filter(|n: &f64| !n.is_nan());
                is_written.set(number.is_some());
                number
            };
            field = field
                .custom_formatter(|_, _| "fits".into())
                .custom_parser(parsed);
        }
        let field = ui.add(field).on_hover_text(hint);
        let field = field.on_disabled_hover_text("Without effect while Fit is on");
        if field.dragged() {
            self.dragged = Some((number, value));
            return None;
        }
        if dragged.is_some() {
            self.dragged = None;
        }
        if is_written.get() {
            return Some(value);
        }
        // The field rounds a number that someone only clicked. As exact as its text is.
        let rounding = 2e-6 * old.abs().max(1.0);
        ((value - old).abs() > rounding).then_some(value)
    }

    /// Draws how the texture lies, in two rows, and returns the line with what was changed.
    fn line_up(&mut self, ui: &mut Ui, target: &Target) -> Option<String> {
        let numbers = ui.horizontal(|ui| self.numbers(ui, target)).inner;
        if is_volume(&target.shape) {
            return numbers; // Water has nothing else.
        }
        ui.horizontal(|ui| same_or_fit(ui, target))
            .inner
            .or(numbers)
    }

    /// Its size, and how far it is moved.
    fn numbers(&mut self, ui: &mut Ui, target: &Target) -> Option<String> {
        let (shape, side) = (&target.shape, target.side);
        let limit = f64::from(MAX_COORDINATE);
        let mut new = None;
        ui.weak("Size");
        let is_fit = shape.is_fit();
        let mut size = shape.number("tile", 2.0)?;
        let mut hint =
            "How many metres one copy of the texture covers. Drag it, or click it to write.";
        let mut does_fit = false;
        if let Some((side, face)) = side {
            let own = shape.size_on(side);
            does_fit = is_fit && own.is_none();
            size = own.unwrap_or(match does_fit {
                // What it looks like now, across.
                true => 1.0 / f64::from(face.paint.u.truncate().length()),
                false => size,
            });
            if does_fit {
                hint = "The texture fits this side, because Fit is on. Drag it, or click it to \
                        write a number, to give this side a size of its own instead.";
            }
        }
        let range = 0.01..=limit;
        let field = |ui: &mut Ui| self.number(ui, Number::Size, size, does_fit, range, hint);
        let field = ui.add_enabled_ui(side.is_some() || !is_fit, field);
        if let Some(size) = field.inner {
            new = Some(match side {
                Some((side, _)) => shape.with_size_on(side, size),
                None => shape.replaced(shape.set("tile", &number(size))),
            });
        }
        if is_volume(shape) {
            return new;
        }
        ui.weak("Shift");
        let own = side.and_then(|(side, _)| shape.shift_on(side));
        let shift = own.or_else(|| shape.shift())?;
        for (i, hint) in [
            "Moves the texture across, in copies of it. Drag it, or click it to write.",
            "Moves the texture down, in copies of it. Drag it, or click it to write.",
        ]
        .into_iter()
        .enumerate()
        {
            let range = -limit..=limit;
            let number = self.number(ui, Number::Shift(i), shift[i], false, range, hint);
            if let Some(value) = number {
                let mut shift = shift;
                shift[i] = value;
                new = Some(match side {
                    Some((side, _)) => shape.with_shift_on(side, shift),
                    None => shape.with_shift(shift),
                });
            }
        }
        new
    }
}

/// What takes numbers away again.
fn same_or_fit(ui: &mut Ui, target: &Target) -> Option<String> {
    let (shape, side) = (&target.shape, target.side);
    let mut is_fit = shape.is_fit();
    let mut new = None;
    let (name, hint, why) = match side {
        Some(_) => (
            "Same as shape",
            "Gives this side the size and the shift of the whole shape again",
            "This side has no size or shift of its own",
        ),
        None => (
            "Same on all sides",
            "Takes away the size and the shift that single sides have of their own",
            "No side has a size or a shift of its own",
        ),
    };
    let same = shape.without_own_numbers(side.map(|(side, _)| side));
    let button = ui.add_enabled(same != shape.text, Button::new(name));
    let button = button.on_hover_text(hint).on_disabled_hover_text(why);
    if button.clicked() {
        new = Some(same);
    }
    let fit = ui.checkbox(&mut is_fit, "Fit");
    let hint = "Stretches the texture over each side of the whole shape exactly once. A side \
                with a size of its own keeps that.";
    if fit.on_hover_text(hint).changed() {
        new = Some(shape.with_fit(is_fit));
    }
    new
}

impl Tool for PaintTool {
    fn name(&self) -> &str {
        "Paint"
    }

    fn icon(&self) -> Icon {
        Icon::PaintRoller
    }

    fn group(&self) -> &str {
        GROUP
    }

    fn hint(&self) -> &str {
        "Gives sides of shapes another texture. Click a side to paint it. Shift and a click only \
         takes over the texture that is there. The numbers line up the side that was clicked \
         last, which is orange."
    }

    fn next_step(&self, _: &Open) -> String {
        let texture = self.shared.borrow().texture.get();
        if let Some((why, _)) = self.refusal.as_ref().filter(|(_, with)| *with == texture) {
            return (*why).into();
        }
        let what = if self.is_whole { "shape" } else { "side" };
        format!("Click a {what} to paint it with {texture}. Shift and a click takes over another.")
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        self.mouse = Some(*mouse);
        if let (Action::Press, Some(map)) = (mouse.action, open.map) {
            requests.extend(self.press(map, mouse, open));
        }
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let Some(map) = open.map else {
            return;
        };
        let mut outline = |line: usize, side: Option<&Face>, color| {
            let mut add = |ends: [Vec3; 2]| lines.push(Line { ends, color });
            if let Some(face) = side {
                return face_edges(face).for_each(add);
            }
            let same = brushes(map).filter(|brush| brush.line == Some(line));
            same.flat_map(edges).for_each(&mut add);
            let volumes = map.volumes.iter().filter(|v| v.line == Some(line));
            volumes
                .flat_map(|v| box_edges((v.min, v.max)))
                .for_each(&mut add);
        };
        let hits = self.mouse.map(|mouse| hits_with_everything(map, &mouse));
        if let Some(hit) = hits.as_ref().and_then(|hits| hits.first()) {
            outline(
                hit.line,
                hit.face.as_ref().filter(|_| self.side(hit).is_some()),
                PALE,
            );
        }
        if let Some(target) = self.target(open) {
            // In front of the other one.
            outline(target.line, target.side.map(|(_, face)| face), COLOR);
        }
    }

    fn options(&mut self, ribbon: &mut Ribbon, open: &Open, requests: &mut Vec<Request>) {
        self.shared.borrow().texture_group(ribbon, open);
        // Before the click on Whole shape, for a number that this click ends.
        let target = self.target(open);
        ribbon.group("Paint", |ui| {
            let whole = ui.checkbox(&mut self.is_whole, "Whole shape");
            whole.on_hover_text(
                "A click paints all sides of the shape, not only one, and the numbers count for \
                 all of them. Sides keep a size and a shift of their own.",
            );
        });
        let owner = target.as_ref().map(|t| {
            let side = t.side.map(|(side, _)| side.to_owned());
            (t.line, side)
        });
        if owner != self.owner {
            self.dragged = None;
            self.owner = owner;
        }
        let Some(target) = target else {
            return;
        };
        let line = target.line;
        let title = match target.side {
            Some((side, _)) => format!("Selected: side {side}, line {line}"),
            None => format!("Selected: all sides, line {line}"),
        };
        ribbon.group(&title, |ui| {
            // What someone writes for one side must not count for the next.
            let new = ui.push_id(self.owner.clone(), |ui| {
                rows(ui, |ui| self.line_up(ui, &target))
            });
            if let Some(new) = new.inner.filter(|new| new != target.shape.text) {
                requests.push(self.replace(open, line, new));
            }
            let button = ui.button("Select same");
            let hint = "Selects every shape with this texture, for the tool Select";
            if button.on_hover_text(hint).clicked() {
                let mut shared = self.shared.borrow_mut();
                let side = shared.side;
                shared.add_same_texture(open);
                shared.side = side;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_api::At;
    use world::EntityTypes;

    /// Runs `check` with this line in an open map.
    fn with_line(line: &str, check: impl FnOnce(&Map, &Open)) {
        let text = format!("isotope-map 1\nspawn at 0 0 0\n{line}\n");
        let map = map_text::parse(text.as_bytes()).unwrap();
        check(
            &map,
            &Open {
                files: &(),
                shown_file: None,
                unsaved: &[],
                folder: "game",
                map_name: "maps/start.map",
                map: Some(&map),
                text: &text,
                revision: line,
                entity_types: &EntityTypes::default(),
                groups: &[],
                library: &(),
                visible_marks: &(),
            },
        );
    }

    fn side(tool: &PaintTool, open: &Open) -> Option<String> {
        let (side, _) = tool.target(open).unwrap().side?;
        Some(side.into())
    }

    /// Shift and a click on a slanted side, or whatever else is there.
    const CLICK: Mouse = Mouse {
        action: Action::Press,
        at: At::Ray {
            from: Vec3::new(5.0, 0.5, 5.0),
            direction: Vec3::new(-0.70710677, 0.0, -0.70710677),
        },
        reach: 0.01,
        has_shift: true,
    };

    #[test]
    fn the_side_stays_chosen_when_the_text_calls_it_something_else() {
        const RAMP: &str = "hull at 0 0 0 at 1 0 0 at 0 0 1 at 0 1 0 at 1 1 0 at 0 1 1 texture a";
        let mut tool = PaintTool::new(Rc::default());
        let named = format!("{RAMP}  tile-on 1,0,1 3");
        with_line(&named, |map, open| {
            assert!(tool.press(map, &CLICK, open).is_none());
            assert_eq!(side(&tool, open).as_deref(), Some("1,0,1"));
            tool.replace(open, 3, RAMP.into());
        });
        with_line(RAMP, |_, open| {
            assert_eq!(side(&tool, open).as_deref(), Some("0.707,0,0.707"));
            tool.is_whole = true;
            assert_eq!(side(&tool, open), None);
            tool.is_whole = false;
            // As the tool Select does it.
            tool.shared.borrow_mut().select([3], open);
            assert_eq!(side(&tool, open), None);
        });
    }

    #[test]
    fn a_model_is_not_painted_and_neither_is_what_is_behind_it() {
        let table = "box min -9 -9 -1 max 9 9 0 texture a\nmodel table at 1 0 0";
        with_line(table, |map, open| {
            let map = crate::aim::tests::with_tables(map.clone());
            let open = Open {
                map: Some(&map),
                ..*open
            };
            let mut tool = PaintTool::new(Rc::default());
            assert!(tool.press(&map, &CLICK, &open).is_none());
            assert!(tool.refusal.as_ref().unwrap().0.contains("model"));
            assert!(tool.target(&open).is_none());
        });
    }

    #[test]
    fn a_shape_without_single_sides_is_lined_up_as_a_whole() {
        let mut tool = PaintTool::new(Rc::default());
        let pillar = "cylinder min 0 0 0 max 1 1 1 texture a";
        with_line(pillar, |map, open| {
            tool.press(map, &CLICK, open);
            assert_eq!(side(&tool, open), None);
            let mut lines = Vec::new();
            tool.draw(open, &mut lines);
            // Around both ends, and up each of its 12 sides.
            assert_eq!(lines.len(), 36);
            assert!(lines.iter().all(|line| line.color == COLOR));
        });
    }
}
