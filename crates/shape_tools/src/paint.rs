// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Gives shapes, or single sides of them, another texture.

use crate::aim::{Hit, brushes, edges, face_edges, hits};
use crate::line::ShapeLine;
use crate::{COLOR, Shared, edit};
use editor_api::egui::Ui;
use editor_api::{Action, Line, Mouse, Open, Request, Tool};
use glam::Vec3;
use map_api::Map;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

pub struct PaintTool {
    shared: Rc<RefCell<Shared>>,
    is_whole: bool,
    /// Where the pointer was last.
    mouse: Option<Mouse>,
}

impl PaintTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self {
            shared,
            is_whole: false,
            mouse: None,
        }
    }

    /// The side that a click paints. None for the whole shape, also of those whose
    /// sides can't have a texture of their own.
    fn side(&self, hit: &Hit) -> Option<&'static str> {
        hit.face.side.filter(|_| !self.is_whole)
    }

    fn paint(&self, map: &Map, mouse: &Mouse, open: &Open) -> Option<Request> {
        let hits = hits(map, mouse);
        let hit = hits.first()?;
        let old = open.text.lines().nth(hit.line - 1)?;
        let shape = ShapeLine::new(old)?;
        let new = shape.painted(self.side(hit), &self.shared.borrow().texture.get())?;
        let change = json!({ "line": hit.line, "remove": 1, "insert": [new] });
        (new != old).then(|| edit(open, change))
    }
}

impl Tool for PaintTool {
    fn name(&self) -> &str {
        "Paint"
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        self.mouse = Some(*mouse);
        if let (Action::Press, Some(map)) = (mouse.action, open.map) {
            requests.extend(self.paint(map, mouse, open));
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

    fn options(&mut self, ui: &mut Ui, open: &Open, _: &mut Vec<Request>) {
        self.shared.borrow().choose_texture(ui, open);
        ui.separator();
        ui.checkbox(&mut self.is_whole, "Whole shape");
    }
}
