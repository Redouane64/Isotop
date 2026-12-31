// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Cuts shapes in two, at any angle.

use crate::aim::{hits, towards_viewer};
use crate::line::tidy;
use crate::select::outline;
use crate::solid::{Plane, Side, Solid};
use crate::split::{Cut, cut};
use crate::{COLOR, GROUP, Shared};
use editor_api::egui::Ui;
use editor_api::{Action, At, Icon, Line, Mouse, Open, Request, Tool};
use glam::Vec3;
use std::cell::RefCell;
use std::rc::Rc;

pub struct CutTool {
    shared: Rc<RefCell<Shared>>,
    drawn: Option<Drawn>,
    keep: Keep,
    /// Why the last click or line did nothing.
    refusal: Option<&'static str>,
}

/// Which part stays.
#[derive(Clone, Copy, PartialEq)]
enum Keep {
    Both,
    /// Of the line, for someone who looks along it from its start.
    Left,
    Right,
}

impl Keep {
    /// 0 for the part behind the plane of a `line_cut`, and 1 for the one in front.
    fn part(self) -> Option<usize> {
        match self {
            Self::Both => None,
            Self::Right => Some(0),
            Self::Left => Some(1),
        }
    }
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

    /// Where it cuts. None in the 3D view, where a line has no depth.
    fn cut(&self, shared: &Shared) -> Option<Cut> {
        let (At::Flat { point: from, along }, At::Flat { point: to, .. }) = (self.from, self.to)
        else {
            return None;
        };
        let ends = [from, to].map(|end| shared.snap(end));
        // A hand is never quite steady.
        let slack = self.reach.max(shared.grid / 2.0);
        let mut way = to - from;
        way[along] = 0.0;
        self.is_drag.then(|| line_cut(ends, way, along, slack))
    }

    /// The parts that take the place of what is selected, or why it can't be cut.
    fn parts(
        &self,
        shared: &Shared,
        open: &Open,
        keep: Keep,
    ) -> Result<(usize, Vec<String>), &'static str> {
        let (Some(map), Some((line, shape))) = (open.map, shared.held(open)) else {
            return Err(match shared.selected.is_empty() {
                true => NOTHING,
                false => "Someone else changed the shape meanwhile. Draw the line again.",
            });
        };
        let solids = Solid::of(map, line);
        if solids.is_empty() {
            return Err(NOT_SOLID);
        }
        let place = self.cut(shared);
        let place = place.ok_or("A line has no depth here. Drag it in a 2D view.")?;
        Ok((line, cut(&shape, &solids, &place, keep.part())?))
    }
}

/// The cut along a line between two places on the grid. In front of its plane is what
/// is at the left of the line. `way` is how the mouse went, before that was snapped.
fn line_cut([a, b]: [Vec3; 2], way: Vec3, along: usize, slack: f32) -> Cut {
    let main = way.abs().max_position();
    let across = 3 - along - main;
    let straight = if way[across].abs() < slack || a[across] == b[across] {
        Some(across)
    } else {
        (a[main] == b[main]).then_some(main)
    };
    let direction = match straight {
        // From the start, whichever way it went a little.
        Some(axis) => {
            let ahead = 3 - along - axis;
            Vec3::AXES[ahead].as_dvec3() * f64::from(way[ahead].signum())
        }
        None => (tidy(b) - tidy(a)).normalize_or_zero(),
    };
    let normal = towards_viewer(along).as_dvec3().cross(direction);
    let distance = normal.dot(tidy(a));
    Cut {
        plane: Plane { normal, distance },
        straight: straight.map(|axis| (axis, a[axis])),
    }
}

const NOTHING: &str = "Click a shape to select it. Then drag a line across it in a 2D view.";
const NOT_SOLID: &str = "Only solid shapes can be cut. Click another one.";

impl CutTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self {
            shared,
            drawn: None,
            keep: Keep::Both,
            refusal: None,
        }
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

    fn hint(&self) -> &str {
        "Cuts a shape in two. Click it, and drag a line across it in a 2D view. A slanted line \
         cuts at an angle."
    }

    fn next_step(&self, open: &Open) -> String {
        let shared = self.shared.borrow();
        if let Some(drawn) = self.drawn.as_ref().filter(|drawn| drawn.is_drag) {
            let is_straight = |cut: Cut| cut.straight.is_some();
            let step = match drawn.cut(&shared).is_some_and(is_straight) {
                true => "Let go to cut it straight here. For an angle, drag further to one side.",
                false => "Let go to cut it here, at an angle.",
            };
            let parts = drawn.parts(&shared, open, self.keep);
            return parts.err().unwrap_or(step).into();
        }
        let step = match open.map.zip(shared.found(open)) {
            None => NOTHING,
            Some((map, (line, _))) if Solid::of(map, line).is_empty() => NOT_SOLID,
            Some(_) => {
                "Drag a line across the shape in a 2D view, straight or slanted. View, 2D views \
                 shows them."
            }
        };
        self.refusal.unwrap_or(step).into()
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        let Some(map) = open.map else {
            return;
        };
        let mut shared = self.shared.borrow_mut();
        match mouse.action {
            Action::Move => {}
            Action::Press => {
                self.refusal = None;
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
                    let hits = hits(map, mouse);
                    if hits.is_empty() {
                        self.refusal = Some("Nothing is there. Click a shape to select it.");
                    }
                    return shared.select_next(hits.iter().map(|hit| hit.line), open);
                }
                match drawn.parts(&shared, open, self.keep) {
                    Ok((line, parts)) => requests.push(shared.replace(open, line, &parts)),
                    Err(why) => self.refusal = Some(why),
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
        let place = self.drawn.as_ref().and_then(|drawn| drawn.cut(&shared));
        let held = shared.held(open);
        let (Some((line, _)), Some(place)) = (held, place) else {
            return outline(map, found).for_each(add);
        };
        let kept = self.keep.part();
        if kept.is_none() {
            outline(map, found).for_each(&mut add);
        }
        let mut show = |solid: &Solid, sides: &[Side]| {
            let edges = sides.iter().flat_map(|side| solid.side_edges(side));
            edges.for_each(&mut add);
        };
        for solid in Solid::of(map, line) {
            match (solid.cut(&place.plane), kept) {
                // Its new side.
                (Some([part, _]), None) => show(&part, &part.sides[part.sides.len() - 1..]),
                (Some(parts), Some(kept)) => show(&parts[kept], &parts[kept].sides),
                (None, Some(kept)) if kept == usize::from(solid.is_in_front(&place.plane)) => {
                    show(&solid, &solid.sides);
                }
                (None, _) => {}
            }
        }
    }

    fn options(&mut self, ui: &mut Ui, _: &Open, _: &mut Vec<Request>) {
        self.shared.borrow_mut().choose_grid(ui);
        ui.separator();
        ui.weak("Keep");
        for (keep, name, hint) in [
            (Keep::Both, "Both", "Both parts stay"),
            (
                Keep::Left,
                "Left",
                "Only the part at the left of the line stays, seen from where you start it",
            ),
            (
                Keep::Right,
                "Right",
                "Only the part at the right of the line stays, seen from where you start it",
            ),
        ] {
            let choice = ui.selectable_value(&mut self.keep, keep, name);
            choice.on_hover_text(hint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cut of a line on the ground, with a grid of 0.5 m.
    fn on_ground(from: [f32; 2], to: [f32; 2]) -> Cut {
        let flat = |[x, y]: [f32; 2]| At::Flat {
            point: Vec3::new(x, y, 0.0),
            along: 2,
        };
        let drawn = Drawn {
            from: flat(from),
            to: flat(to),
            reach: 0.1,
            is_drag: true,
        };
        drawn.cut(&Shared::default()).unwrap()
    }

    #[test]
    fn only_a_line_that_is_clearly_slanted_cuts_at_an_angle() {
        for (from, to, straight) in [
            // Not quite straight, also where the ends are nearest to other grid lines.
            ([0.1, 0.0], [-0.1, 3.0], Some((0, 0.0))),
            ([0.24, 0.0], [0.26, 3.0], Some((0, 0.0))),
            ([3.0, 1.1], [0.0, 1.3], Some((1, 1.0))),
            ([0.0, 0.0], [0.5, 3.0], None),
            ([0.1, 0.1], [2.1, 1.9], None),
            // On the grid, both ends are at the same height, or at the same place.
            ([0.0, 0.7], [3.0, 0.3], Some((1, 0.5))),
            ([0.24, 0.0], [-0.2, 0.3], Some((0, 0.0))),
        ] {
            assert_eq!(on_ground(from, to).straight, straight, "{from:?} {to:?}");
        }
    }

    #[test]
    fn the_left_of_the_line_is_in_front_of_the_plane() {
        for (to, left) in [
            ([0.0, 2.0], [-1.0, 0.0]),
            ([0.0, -2.0], [1.0, 0.0]),
            ([2.0, 0.0], [0.0, 1.0]),
            ([-2.0, 2.0], [-1.0, -1.0]),
        ] {
            let normal = on_ground([0.0, 0.0], to).plane.normal;
            let left = Vec3::new(left[0], left[1], 0.0).as_dvec3().normalize();
            assert!(normal.distance(left) < 1e-6, "{to:?}: {normal}");
        }
        assert_eq!(Keep::Left.part(), Some(1));
        // From the front, with +X to the right and +Z up.
        let cut = line_cut([Vec3::ZERO, Vec3::Z], Vec3::Z, 1, 0.1);
        assert_eq!(cut.plane.normal, Vec3::NEG_X.as_dvec3());
    }
}
