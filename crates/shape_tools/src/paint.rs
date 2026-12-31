// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Gives shapes, or single sides of them, another texture, and lines it up.

use crate::aim::{Hit, brushes, edges, face_edges, hits};
use crate::line::{ShapeLine, number};
use crate::{COLOR, GROUP, Shared};
use editor_api::egui::{DragValue, Ui};
use editor_api::{Action, Icon, Line, Mouse, Open, Request, Tool};
use glam::Vec3;
use map_api::{MAX_COORDINATE, Map};
use std::cell::RefCell;
use std::ops::RangeInclusive;
use std::rc::Rc;

pub struct PaintTool {
    shared: Rc<RefCell<Shared>>,
    is_whole: bool,
    /// Where the pointer was last.
    mouse: Option<Mouse>,
    /// The number that the mouse is dragging, and what it is by now.
    dragged: Option<(Number, f64)>,
}

/// What people can change about how the texture of a shape lies.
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
            dragged: None,
        }
    }

    /// The side that a click paints. None for the whole shape, also of those whose
    /// sides can't have a texture of their own.
    fn side(&self, hit: &Hit) -> Option<&'static str> {
        hit.face.side.filter(|_| !self.is_whole)
    }

    /// Paints what is under the pointer, or with Shift only takes over its texture.
    /// Either way, that shape is the one to line up from now on.
    fn press(&self, map: &Map, mouse: &Mouse, open: &Open) -> Option<Request> {
        let hits = hits(map, mouse);
        let hit = hits.first()?;
        let mut shared = self.shared.borrow_mut();
        shared.select([hit.line], open);
        if mouse.has_shift {
            let texture = &map.textures[hit.face.paint.texture];
            shared.texture.set(texture);
            return None;
        }
        let (line, shape) = shared.held(open)?;
        let new = shape.painted(self.side(hit), &shared.texture.get())?;
        (new != shape.text).then(|| shared.replace(open, line, &[new]))
    }

    /// Returns the new number once the mouse lets go of it, or it was written.
    fn number(
        &mut self,
        ui: &mut Ui,
        number: Number,
        old: f64,
        range: RangeInclusive<f64>,
    ) -> Option<f64> {
        let dragged = self.dragged.filter(|(other, _)| *other == number);
        let mut value = dragged.map_or(old, |(_, value)| value);
        let field = DragValue::new(&mut value)
            .range(range)
            .clamp_existing_to_range(false)
            .speed(0.01)
            // As many as `line::number` writes.
            .max_decimals(6)
            .update_while_editing(false);
        let field = ui.add(field);
        if field.dragged() {
            self.dragged = Some((number, value));
            return None;
        }
        if dragged.is_some() {
            self.dragged = None;
        }
        // The field rounds a number that someone only clicked. As exact as its text is.
        let rounding = 2e-6 * old.abs().max(1.0);
        ((value - old).abs() > rounding).then_some(value)
    }

    /// Draws how the texture lies, and returns the line with what was changed.
    fn line_up(&mut self, ui: &mut Ui, shape: &ShapeLine) -> Option<String> {
        let limit = f64::from(MAX_COORDINATE);
        let mut new = None;
        let mut is_fit = shape.is_fit();
        ui.weak("Size");
        let size = shape.number("tile", 2.0)?;
        let field = |ui: &mut Ui| self.number(ui, Number::Size, size, 0.01..=limit);
        let field = ui.add_enabled_ui(!is_fit, field);
        let hint = "How many metres one copy of the texture covers";
        field.response.on_hover_text(hint);
        if let Some(size) = field.inner {
            new = Some(shape.replaced(shape.set("tile", &number(size))));
        }
        let fit = ui.checkbox(&mut is_fit, "Fit");
        let hint = "Stretches the texture over each side exactly once";
        if fit.on_hover_text(hint).changed() {
            new = Some(shape.with_fit(is_fit));
        }
        ui.weak("Shift")
            .on_hover_text("Moves the texture, in copies of it");
        let shift = shape.shift()?;
        for i in 0..2 {
            if let Some(value) = self.number(ui, Number::Shift(i), shift[i], -limit..=limit) {
                let mut shift = shift;
                shift[i] = value;
                new = Some(shape.with_shift(shift));
            }
        }
        new
    }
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

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        self.mouse = Some(*mouse);
        if let (Action::Press, Some(map)) = (mouse.action, open.map) {
            requests.extend(self.press(map, mouse, open));
        }
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let (Some(map), Some(mouse)) = (open.map, &self.mouse) else {
            return;
        };
        let hits = hits(map, mouse);
        let Some(hit) = hits.first() else {
            return;
        };
        let mut add = |ends: [Vec3; 2]| lines.push(Line { ends, color: COLOR });
        match self.side(hit) {
            Some(_) => face_edges(hit.face).for_each(add),
            None => {
                let same = brushes(map).filter(|brush| brush.line == Some(hit.line));
                same.flat_map(edges).for_each(&mut add);
            }
        }
    }

    fn options(&mut self, ui: &mut Ui, open: &Open, requests: &mut Vec<Request>) {
        self.shared.borrow().choose_texture(ui, open);
        ui.separator();
        ui.checkbox(&mut self.is_whole, "Whole shape");
        ui.separator();
        let found = self.shared.borrow().found(open);
        let shape = found.and_then(|(line, text)| Some((line, ShapeLine::new(text)?)));
        let Some((line, shape)) = shape.filter(|(_, shape)| shape.texture().is_some()) else {
            self.dragged = None;
            ui.weak("Click to paint. Shift and a click only takes over a texture.");
            return;
        };
        // What someone writes for one shape must not count for the next.
        let new = ui.push_id(line, |ui| self.line_up(ui, &shape)).inner;
        if let Some(new) = new.filter(|new| new != shape.text) {
            requests.push(self.shared.borrow_mut().replace(open, line, &[new]));
        }
        let button = ui.button("Select same");
        let hint = "Selects every shape with this texture, for the tool Select";
        if button.on_hover_text(hint).clicked() {
            self.shared.borrow_mut().add_same_texture(open);
        }
        ui.weak(format!("Line {line}"));
    }
}
