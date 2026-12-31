// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Cuts boxes in two.

use crate::aim::{box_edges, hits};
use crate::line::ShapeLine;
use crate::select::outline;
use crate::split::{cut, plain_box};
use crate::{COLOR, GROUP, Shared};
use editor_api::egui::Ui;
use editor_api::{Action, At, Icon, Line, Mouse, Open, Request, Tool};
use std::cell::RefCell;
use std::rc::Rc;

pub struct CutTool {
    shared: Rc<RefCell<Shared>>,
    drawn: Option<Drawn>,
}

/// While the button is held.
struct Drawn {
    from: At,
    to: At,
    /// How far the mouse has to go before this is no click any more.
    reach: f32,
    is_drag: bool,
}

impl Drawn {
    fn drag(&mut self, to: At) {
        self.to = to;
        let way = match (self.from, to) {
            (At::Flat { point: a, .. }, At::Flat { point: b, .. }) => b - a,
            (At::Ray { direction: a, .. }, At::Ray { direction: b, .. }) => b - a,
            _ => return,
        };
        self.is_drag |= way.length() > self.reach;
    }

    /// The axis that it cuts across, and where, on the grid. None in the 3D view,
    /// where a line has no depth.
    fn place(&self, shared: &Shared) -> Option<(usize, f32)> {
        let (At::Flat { point: from, along }, At::Flat { point: to, .. }) = (self.from, self.to)
        else {
            return None;
        };
        let mut way = (to - from).abs();
        way[along] = 0.0;
        let axis = 3 - along - way.max_position();
        self.is_drag.then(|| (axis, shared.snap(from)[axis]))
    }
}

impl CutTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        let drawn = None;
        Self { shared, drawn }
    }
}

impl Tool for CutTool {
    fn name(&self) -> &str {
        "Cut"
    }

    fn icon(&self) -> Icon {
        Icon::Scissors
    }

    fn group(&self) -> &str {
        GROUP
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        let Some(map) = open.map else {
            return;
        };
        let mut shared = self.shared.borrow_mut();
        match mouse.action {
            Action::Move => {}
            Action::Press => {
                // From now on, nobody else may change it.
                let found = shared.found(open);
                shared.select(found.map(|(line, _)| line), open);
                self.drawn = Some(Drawn {
                    from: mouse.at,
                    to: mouse.at,
                    reach: mouse.reach,
                    is_drag: false,
                });
            }
            Action::Drag => {
                if let Some(drawn) = &mut self.drawn {
                    drawn.drag(mouse.at);
                }
            }
            Action::Release => {
                let Some(drawn) = self.drawn.take() else {
                    return;
                };
                if !drawn.is_drag {
                    return shared.select_next(hits(map, mouse).iter().map(|hit| hit.line), open);
                }
                let held = shared.held(open);
                if let Some((line, shape)) = held
                    && let Some((axis, at)) = drawn.place(&shared)
                    && let Some(parts) = cut(&shape, axis, at)
                {
                    requests.push(shared.replace(open, line, &parts));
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
        outline(map, found).for_each(&mut add);
        let held = shared.held(open);
        let place = self.drawn.as_ref().and_then(|drawn| drawn.place(&shared));
        if let Some((_, shape)) = held
            && let Some((axis, at)) = place
            && cut(&shape, axis, at).is_some()
            && let Some((mut min, mut max)) = plain_box(&shape)
        {
            (min[axis], max[axis]) = (at, at);
            box_edges((min, max)).for_each(add);
        }
    }

    fn options(&mut self, ui: &mut Ui, open: &Open, _: &mut Vec<Request>) {
        let mut shared = self.shared.borrow_mut();
        shared.choose_grid(ui);
        ui.separator();
        let shape = shared.found(open).map(|(_, text)| ShapeLine::new(text));
        ui.weak(match shape {
            None => "Click a box to select it.",
            Some(shape) if shape.as_ref().and_then(plain_box).is_none() => {
                "Only a box without turn, pitch or roll can be cut."
            }
            Some(_) => "Drag a line across the box in a 2D view.",
        });
    }
}
