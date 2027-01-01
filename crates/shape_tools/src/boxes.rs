// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws new boxes, and other shapes that fill a box.

use crate::aim::{Surface, hits_with_models};
use crate::form::{Dragged, Form};
use crate::{COLOR, GROUP, Shared, edit, size};
use editor_api::{Action, At, Icon, Line, Mouse, Open, Request, Ribbon, RibbonButton, Tool};
use glam::Vec3;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

pub struct BoxTool {
    shared: Rc<RefCell<Shared>>,
    /// What it draws.
    form: Form,
    drawn: Option<Drawn>,
    /// Why the last click made no shape.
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

    /// The same with how it was drawn.
    fn dragged(&self, shared: &Shared) -> Option<Dragged> {
        let (min, max) = self.bounds(shared)?;
        Some(Dragged {
            min,
            max,
            axis: self.surface.axis,
            hangs: self.way.is_some_and(|way| way < 0.0),
            way: self.corners[1] - self.corners[0],
        })
    }
}

impl BoxTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self {
            shared,
            form: Form::Box,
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
        self.form.hint()
    }

    fn next_step(&self, _: &Open) -> String {
        if let Some(drawn) = &self.drawn {
            let shared = self.shared.borrow();
            let Some(dragged) = drawn.dragged(&shared) else {
                return "Drag to the opposite corner.".into();
            };
            let size = size((dragged.min, dragged.max));
            return match self.form.line(&dragged, shared.grid, "") {
                Ok(_) => format!("{size}. Let go to make the {}.", self.form.name()),
                Err(why) => format!("{size}. {why}"),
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
                let Some(dragged) = drawn.dragged(&shared) else {
                    self.refusal = Some(match drawn.is_drag {
                        false => {
                            let article = if self.form == Form::Arch { "An" } else { "A" };
                            let name = self.form.name();
                            format!(
                                "{article} {name} needs two corners: hold the left mouse button \
                                 and drag."
                            )
                        }
                        true => format!(
                            "Thinner than the grid of {} m. Drag further in both directions, or \
                             choose a smaller grid.",
                            shared.grid
                        ),
                    });
                    return;
                };
                let texture = shared.texture.get();
                let line = match self.form.line(&dragged, shared.grid, &texture) {
                    Ok(line) => line,
                    Err(why) => {
                        self.refusal = Some(why.into());
                        return;
                    }
                };
                // After the last shape of the world, or else at the end.
                let shapes = open.map.iter().flat_map(|map| &map.brushes);
                let last = shapes.filter_map(|brush| brush.line).max();
                let last = last.unwrap_or_else(|| open.text.lines().count());
                requests.push(edit(open, json!({ "line": last + 1, "insert": [line] })));
                shared.last = (dragged.min, dragged.max);
            }
        }
    }

    fn draw(&self, _: &Open, lines: &mut Vec<Line>) {
        let shared = self.shared.borrow();
        let dragged = self.drawn.as_ref().and_then(|drawn| drawn.dragged(&shared));
        let edges = dragged.map(|dragged| self.form.outline(&dragged, shared.grid));
        let edges = edges.into_iter().flatten();
        lines.extend(edges.map(|ends| Line { ends, color: COLOR }));
    }

    fn options(&mut self, ribbon: &mut Ribbon, open: &Open, _: &mut Vec<Request>) {
        ribbon.group("Shape", |ui| {
            for form in Form::ALL {
                let button = RibbonButton::new(form.icon(), form.title())
                    .choice(form == self.form)
                    .spoken(form.spoken());
                if ui.add(button).on_hover_text(form.about()).clicked() {
                    self.form = form;
                    self.refusal = None;
                }
            }
        });
        let mut shared = self.shared.borrow_mut();
        shared.texture_group(ribbon, open);
        if shared.grid_group(ribbon) {
            self.refusal = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drag on a surface across this axis, with the steps of this grid. What comes out
    /// of the surface is 1 m deep. Gives the line, the parts of the shape in the map, and
    /// the box that people saw.
    fn draw(
        form: Form,
        (axis, way): (usize, Option<f32>),
        [from, to]: [[f32; 3]; 2],
        grid: f32,
    ) -> Result<(String, Vec<map_api::Brush>, Dragged), &'static str> {
        let shared = Shared {
            grid,
            ..Shared::default()
        };
        let height = from[axis];
        let drawn = Drawn {
            surface: Surface { axis, height },
            from: from.into(),
            reach: 0.1,
            is_drag: true,
            corners: [from, to].map(Vec3::from),
            way,
        };
        let dragged = drawn.dragged(&shared).unwrap();
        assert!(!form.outline(&dragged, grid).is_empty());
        let line = form.line(&dragged, grid, "a")?;
        let text = format!("isotope-map 1\nspawn at 900 900 900\n{line}\n");
        let map = map_text::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{line}"));
        let parts = map.brushes.iter().map(|brush| brush.bounds());
        let (min, max) = parts.fold((Vec3::MAX, Vec3::MIN), |(min, max), part| {
            (min.min(part.0), max.max(part.1))
        });
        let off = (min - dragged.min).abs().max((max - dragged.max).abs());
        assert!(off.max_element() < 1e-3, "{line}: {min} {max}");
        Ok((line, map.brushes, dragged))
    }

    const FLOOR: (usize, Option<f32>) = (2, Some(1.0));
    const CEILING: (usize, Option<f32>) = (2, Some(-1.0));
    const WALL: (usize, Option<f32>) = (0, Some(1.0));
    const FRONT: (usize, Option<f32>) = (1, None);

    #[test]
    fn a_ramp_rises_as_it_was_drawn() {
        for (surface, to, expected) in [
            (FLOOR, [3.0, 1.0, 0.0], "rises +x"),
            (FLOOR, [-3.0, 1.0, 0.0], "rises -x"),
            (FLOOR, [1.0, 3.0, 0.0], "rises +y"),
            (FLOOR, [1.0, -3.0, 0.0], "rises -y"),
            (CEILING, [3.0, 1.0, 0.0], "drops +x"),
            (WALL, [0.0, 2.0, 1.0], "rises +y"),
            (WALL, [0.0, 2.0, -1.0], "rises -y"),
            (FRONT, [-2.0, 0.0, -1.0], "rises +x"),
            (FRONT, [-2.0, 0.0, 1.0], "rises -x"),
        ] {
            let (line, ..) = draw(Form::Ramp, surface, [[0.0; 3], to], 0.5).unwrap();
            assert!(line.starts_with("wedge min "), "{line}");
            assert!(line.ends_with(expected), "{line}: {expected}");
        }
    }

    #[test]
    fn what_is_drawn_is_the_outline_of_the_ramp() {
        for surface in [FLOOR, CEILING] {
            let corners = [[0.0; 3], [-3.0, 1.0, 0.0]];
            let (_, parts, dragged) = draw(Form::Ramp, surface, corners, 0.5).unwrap();
            let real = parts[0].faces().iter().flat_map(|face| face.corners());
            let real: Vec<_> = real.collect();
            let drawn = Form::Ramp.outline(&dragged, 0.5);
            let is_real = |p: &Vec3| real.iter().any(|q| q.distance(*p) < 1e-3);
            assert!(drawn.as_flattened().iter().all(is_real), "{drawn:?}");
        }
    }

    #[test]
    fn a_cylinder_stands_on_its_surface() {
        for (surface, to, expected) in [
            (FLOOR, [1.0, 2.0, 0.0], "texture a  sides 16"),
            (WALL, [0.0, 2.0, 1.0], "texture a  along x  sides 16"),
            (FRONT, [1.0, 0.0, 2.0], "texture a  along y  sides 16"),
        ] {
            let (line, ..) = draw(Form::Cylinder, surface, [[0.0; 3], to], 0.5).unwrap();
            assert!(line.ends_with(expected), "{line}");
        }
    }

    #[test]
    fn people_walk_through_an_arch() {
        for (surface, to, size, middle) in [
            (FLOOR, [4.0, 1.0, 0.0], "along y", [2.0, 0.5, 0.1]),
            (FLOOR, [-1.0, 4.0, 0.0], "along x", [-0.5, 2.0, 0.1]),
            (WALL, [0.0, 4.0, 2.0], "along x", [0.5, 2.0, 0.1]),
            (FRONT, [4.0, 0.0, 2.0], "along y", [2.0, 0.5, 0.1]),
        ] {
            let (line, parts, _) = draw(Form::Arch, surface, [[0.0; 3], to], 0.5).unwrap();
            assert!(line.contains(size), "{line}");
            let middle = Vec3::from(middle);
            assert!(!parts.iter().any(|part| part.contains(middle)), "{line}");
        }
        let (line, ..) = draw(Form::Arch, FRONT, [[0.0; 3], [4.0, 0.0, 2.0]], 0.5).unwrap();
        let expected = "arch min 0 0 -2  max 4 1 2  texture a  along y  from 0 to 180  \
                        thickness 0.5";
        assert_eq!(line, expected);
    }

    #[test]
    fn the_map_format_accepts_every_size() {
        let sizes = [0.05, 0.1, 0.5, 3.0, 40.0, 900.0];
        let (mut all, mut ramps, mut arches) = (0, 0, 0);
        for form in Form::ALL {
            for (a, b) in sizes.iter().flat_map(|a| sizes.map(|b| (*a, b))) {
                for (surface, to) in [
                    (FLOOR, [a, b, 0.0]),
                    (CEILING, [-a, b, 0.0]),
                    (WALL, [0.0, a, -b]),
                    (FRONT, [-a, 0.0, b]),
                ] {
                    let from = Vec3::from([0.35, -0.15, 0.1]);
                    let to = from + Vec3::from(to);
                    let done = draw(form, surface, [from.into(), to.into()], 0.05);
                    all += 1;
                    match form {
                        Form::Ramp => ramps += usize::from(done.is_ok()),
                        Form::Arch => arches += usize::from(done.is_ok()),
                        _ => assert!(done.is_ok()),
                    }
                }
            }
        }
        // All but the very flat and narrow ones.
        let all = all / Form::ALL.len();
        assert!(ramps > all * 2 / 3, "{ramps} of {all}");
        assert!(arches > all * 3 / 5, "{arches} of {all}");
    }

    #[test]
    fn what_the_map_format_refuses_is_not_made() {
        for (from, to) in [
            ([0.0; 3], [900.0, 0.0, 0.05]),
            ([0.0, 0.0, -999.0], [4.0, 0.0, -995.0]),
        ] {
            assert!(draw(Form::Arch, FRONT, [from, to], 0.05).is_err());
        }
        assert!(draw(Form::Ramp, FLOOR, [[0.0; 3], [900.0, 1.0, 0.0]], 0.05).is_err());
    }
}
