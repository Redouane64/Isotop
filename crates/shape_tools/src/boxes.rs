// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws new boxes.

use crate::aim::{Surface, box_edges, hits_with_models};
use crate::line::box_line;
use crate::{COLOR, GROUP, Shared, edit, size};
use editor_api::egui::Ui;
use editor_api::{Action, At, Icon, Line, Mouse, Open, Request, Tool};
use glam::Vec3;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

pub struct BoxTool {
    shared: Rc<RefCell<Shared>>,
    drawn: Option<Drawn>,
    /// Why the last click made no box.
    refusal: Option<String>,
}

/// While the button is held.
struct Drawn {
    surface: Surface,
    from: Vec3,
    /// How far the mouse has to go before this is no click any more.
    reach: f32,
    is_drag: bool,
    /// On the grid.
    corners: [Vec3; 2],
    /// Which way it grows out of the surface. None in a 2D view, where it is as deep
    /// as the last one.
    way: Option<f32>,
}

impl Drawn {
    fn start(shared: &Shared, mouse: &Mouse, open: &Open) -> Option<Self> {
        let (surface, way) = match mouse.at {
            At::Flat { along, .. } => {
                let (axis, height) = (along, 0.0);
                (Surface { axis, height }, None)
            }
            At::Ray { from, .. } => match hits_with_models(open.map?, mouse).first() {
                Some(hit) => {
                    let surface = hit.surface();
                    (surface, Some(hit.normal[surface.axis].signum()))
                }
                // Where the floor would be.
                None => {
                    let (axis, height) = (2, 0.0);
                    (Surface { axis, height }, Some(from.z.signum()))
                }
            },
        };
        let point = surface.point(mouse.at)?;
        let corner = shared.snap(point);
        let distance = match mouse.at {
            At::Flat { .. } => 1.0,
            At::Ray { from, .. } => from.distance(point),
        };
        Some(Self {
            surface,
            from: point,
            reach: mouse.reach * distance,
            is_drag: false,
            corners: [corner; 2],
            way,
        })
    }

    /// None while it has no size.
    fn bounds(&self, shared: &Shared) -> Option<(Vec3, Vec3)> {
        let [a, b] = self.corners;
        let (mut min, mut max) = (a.min(b), a.max(b));
        let Surface { axis, height } = self.surface;
        let (low, high) = (shared.last.0[axis], shared.last.1[axis]);
        (min[axis], max[axis]) = match self.way {
            None => (low, high),
            Some(way) => {
                let end = height + way * (high - low);
                (height.min(end), height.max(end))
            }
        };
        ((max - min).min_element() > 0.001).then_some((min, max))
    }
}

impl BoxTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self {
            shared,
            drawn: None,
            refusal: None,
        }
    }
}

impl Tool for BoxTool {
    fn name(&self) -> &str {
        "Box"
    }

    fn icon(&self) -> Icon {
        Icon::Box
    }

    fn group(&self) -> &str {
        GROUP
    }

    fn hint(&self) -> &str {
        "Makes a box. Hold the left mouse button on one corner, drag to the opposite one, and let \
         go."
    }

    fn next_step(&self, _: &Open) -> String {
        if let Some(drawn) = &self.drawn {
            return match drawn.bounds(&self.shared.borrow()) {
                Some(bounds) => format!("{}. Let go to make the box.", size(bounds)),
                None => "Drag to the opposite corner.".into(),
            };
        }
        let start = "Drag from one corner to the other. In the 3D view, start on a surface.";
        self.refusal.clone().unwrap_or_else(|| start.into())
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        let mut shared = self.shared.borrow_mut();
        match mouse.action {
            Action::Move => {}
            Action::Press => {
                self.drawn = Drawn::start(&shared, mouse, open);
                self.refusal = match self.drawn {
                    Some(_) => None,
                    None => Some("Nothing is there. Start on a surface.".into()),
                };
            }
            Action::Drag => {
                if let Some(drawn) = &mut self.drawn
                    && let Some(point) = drawn.surface.point(mouse.at)
                {
                    drawn.corners[1] = shared.snap(point);
                    drawn.is_drag |= drawn.from.distance(point) > drawn.reach;
                }
            }
            Action::Release => {
                let Some(drawn) = self.drawn.take() else {
                    return;
                };
                let Some((min, max)) = drawn.bounds(&shared) else {
                    self.refusal = Some(match drawn.is_drag {
                        false => {
                            "A box needs two corners: hold the left mouse button and drag.".into()
                        }
                        true => format!(
                            "Thinner than the grid of {} m. Drag further in both directions, or \
                             choose a smaller grid.",
                            shared.grid
                        ),
                    });
                    return;
                };
                // After the last shape of the world, or else at the end.
                let shapes = open.map.iter().flat_map(|map| &map.brushes);
                let last = shapes.filter_map(|brush| brush.line).max();
                let last = last.unwrap_or_else(|| open.text.lines().count());
                let line = box_line(min, max, &shared.texture.get());
                requests.push(edit(open, json!({ "line": last + 1, "insert": [line] })));
                shared.last = (min, max);
            }
        }
    }

    fn draw(&self, _: &Open, lines: &mut Vec<Line>) {
        let shared = self.shared.borrow();
        let bounds = self.drawn.as_ref().and_then(|drawn| drawn.bounds(&shared));
        let edges = bounds.into_iter().flat_map(box_edges);
        lines.extend(edges.map(|ends| Line { ends, color: COLOR }));
    }

    fn options(&mut self, ui: &mut Ui, open: &Open, _: &mut Vec<Request>) {
        let mut shared = self.shared.borrow_mut();
        if shared.choose_grid(ui) {
            self.refusal = None;
        }
        ui.separator();
        shared.choose_texture(ui, open);
    }
}
