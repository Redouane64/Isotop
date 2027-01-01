// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How the tools of modules use the mouse in the views, and draw over the 3D one.

use super::{Added, Ask, Shown};
use editor_api::{Action, At, Dragged, Line, Mouse, Tools};
use glam::{Vec2, Vec3};
use render_api::Camera;
use ui_egui::egui::{DragAndDrop, Id, Popup, Pos2, Rect, Response, Ui, vec2};

/// What the mouse does with the tool that is chosen.
#[derive(Default)]
pub struct Hand {
    /// The view where the button was pressed.
    held: Option<Id>,
    /// The tool that can place what people drag from a panel, by its number, while that is
    /// over a view.
    pub taker: Option<usize>,
}

/// Whether people drag something from a panel that a tool may take.
pub fn is_carrying(ui: &Ui) -> bool {
    DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx())
}

impl Hand {
    /// Everything that happened in a view since the last frame. `at` finds a point
    /// of the screen in the map.
    pub fn watch(
        &mut self,
        ui: &Ui,
        view: &Response,
        reach: f32,
        at: impl Fn(Pos2) -> At,
        found: &mut Vec<Mouse>,
    ) {
        let (pointer, has_shift) = ui.input(|input| (input.pointer.clone(), input.modifiers.shift));
        let mut add = |action, p| {
            let at = at(p);
            found.push(Mouse {
                action,
                at,
                reach,
                has_shift,
            });
        };
        let latest = pointer.latest_pos();
        if is_carrying(ui) {
            self.held = None;
            if let Some(latest) = latest.filter(|_| view.contains_pointer()) {
                add(Action::Move, latest);
                if pointer.primary_released() {
                    add(Action::Press, latest);
                    add(Action::Release, latest);
                }
            }
            return;
        }
        if view.contains_pointer()
            && pointer.primary_pressed()
            // Such a click only closes the menu.
            && !Popup::is_any_open(ui.ctx())
            && let Some(start) = pointer.press_origin().or(latest)
        {
            self.held = Some(view.id);
            add(Action::Press, start);
        }
        let Some(latest) = latest else {
            return;
        };
        let is_held = self.held == Some(view.id);
        if pointer.delta() != vec2(0.0, 0.0) {
            if is_held {
                add(Action::Drag, latest);
            } else if view.hovered() {
                add(Action::Move, latest);
            }
        }
        if is_held && !pointer.primary_down() {
            self.held = None;
            add(Action::Release, latest);
        }
    }
}

impl Shown {
    /// Lets a tool place what people drag from a panel over a view. Returns false if there
    /// is nothing like that, so that the chosen tool goes on.
    pub(super) fn carry(
        &mut self,
        ui: &Ui,
        mouse: &mut Vec<Mouse>,
        added: &mut Added,
        lines: &mut Vec<Line>,
        asks: &mut Vec<Ask>,
    ) -> bool {
        let taker = self.taker(ui, mouse, &mut added.tools);
        if std::mem::replace(&mut added.hand.taker, taker) != taker {
            // The bottom of the window, which says what to do, was drawn before.
            ui.ctx().request_repaint();
        }
        let Some(i) = taker else {
            return false;
        };
        let (tool, open) = (&mut added.tools.0[i], self.open());
        let mut requests = Vec::new();
        for mouse in &*mouse {
            tool.mouse(mouse, &open, &mut requests);
        }
        if !mouse.iter().any(|mouse| mouse.action == Action::Release) {
            tool.draw(&open, lines);
        } else if requests.is_empty() {
            let why = tool.next_step(&open);
            self.refused = Some(format!("Nothing was placed. {why}"));
        }
        asks.extend(requests.into_iter().map(Ask::RunWith));
        true
    }

    /// The first tool that takes what people drag. If there is none, `mouse` is empty
    /// afterwards, because the chosen tool must not get that.
    fn taker(&self, ui: &Ui, mouse: &mut Vec<Mouse>, tools: &mut Tools) -> Option<usize> {
        let dragged = DragAndDrop::payload::<Dragged>(ui.ctx())?;
        if mouse.is_empty() {
            return None;
        }
        let open = self.open();
        let taker = (tools.0.iter_mut()).position(|tool| tool.takes(&dragged, &open));
        if taker.is_none() {
            mouse.clear();
        }
        taker
    }
}

/// Each is positive on the side of an edge of the picture that can be seen, for a
/// point from `Sight::seen` and the nearest depth.
const INSIDES: [fn(Vec3, f32) -> f32; 5] = [
    |p, near| p.z - near,
    |p, _| p.z - p.x,
    |p, _| p.z + p.x,
    |p, _| p.z - p.y,
    |p, _| p.z + p.y,
];

/// The 3D view on the screen.
pub struct Sight {
    /// What the camera shows, in points. Panels can cover part of it.
    rect: Rect,
    eye: Vec3,
    near: f32,
    /// To the middle of `rect`, and from there to its right and upper edge.
    forward: Vec3,
    right: Vec3,
    up: Vec3,
}

impl Sight {
    pub fn new(camera: &Camera, rect: Rect) -> Self {
        let [forward, right, up] = camera.rays(rect.width() / rect.height());
        Self {
            rect,
            eye: camera.position,
            near: camera.near,
            forward,
            right,
            up,
        }
    }

    pub fn at(&self, p: Pos2) -> At {
        let from_middle = (p - self.rect.center()) / (self.rect.size() / 2.0);
        let way = self.forward + self.right * from_middle.x - self.up * from_middle.y;
        At::Ray {
            from: self.eye,
            direction: way.normalize(),
        }
    }

    /// Metres for some points of the screen, a metre away.
    pub fn reach(&self, points: f32) -> f32 {
        points * self.up.length() / (self.rect.height() / 2.0)
    }

    pub fn eye(&self) -> Vec3 {
        self.eye
    }

    /// How far a point is from the camera, in metres.
    pub fn distance(&self, p: Vec3) -> f32 {
        self.eye.distance(p)
    }

    /// From -1 to 1 in the picture, once divided by the depth.
    fn seen(&self, p: Vec3) -> Vec3 {
        let p = p - self.eye;
        let across = |edge: Vec3| p.dot(edge) / edge.length_squared();
        let across = Vec2::new(across(self.right), across(self.up));
        across.extend(p.dot(self.forward))
    }

    fn on_screen(&self, seen: Vec3) -> Pos2 {
        let half = self.rect.size() / 2.0;
        self.rect.center() + vec2(seen.x / seen.z, -seen.y / seen.z) * half
    }

    /// Where the camera shows a point.
    pub fn point(&self, p: Vec3) -> Option<Pos2> {
        let seen = self.seen(p);
        let is_inside = INSIDES.iter().all(|inside| inside(seen, self.near) >= 0.0);
        is_inside.then(|| self.on_screen(seen))
    }

    /// The same, also beside the picture, but not behind the camera.
    pub fn ahead(&self, p: Vec3) -> Option<Pos2> {
        let seen = self.seen(p);
        (seen.z >= self.near).then(|| self.on_screen(seen))
    }

    /// The part of a flat, convex face that the camera shows, on the screen.
    pub fn face(&self, corners: &[Vec3]) -> Vec<Pos2> {
        let mut left: Vec<Vec3> = corners.iter().map(|p| self.seen(*p)).collect();
        for inside in INSIDES {
            let next = left.iter().cycle().skip(1);
            let mut kept = Vec::new();
            for (&a, &b) in left.iter().zip(next) {
                let (start, end) = (inside(a, self.near), inside(b, self.near));
                if start >= 0.0 {
                    kept.push(a);
                }
                if (start >= 0.0) != (end >= 0.0) {
                    kept.push(a + (b - a) * (start / (start - end)));
                }
            }
            left = kept;
        }
        left.into_iter().map(|p| self.on_screen(p)).collect()
    }

    /// The part of a line that the camera shows, on the screen.
    pub fn cut(&self, line: &Line) -> Option<[Pos2; 2]> {
        let [a, b] = line.ends.map(|p| self.seen(p));
        let (mut from, mut to) = (0.0f32, 1.0f32);
        for inside in INSIDES {
            let (start, end) = (inside(a, self.near), inside(b, self.near));
            if start < 0.0 && end < 0.0 {
                return None;
            }
            let crossing = start / (start - end);
            if start < 0.0 {
                from = from.max(crossing);
            } else if end < 0.0 {
                to = to.min(crossing);
            }
        }
        let on_screen = |share: f32| self.on_screen(a + (b - a) * share);
        (from <= to).then(|| [on_screen(from), on_screen(to)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::scene::camera;
    use ui_egui::egui::{Color32, pos2};

    fn sight() -> Sight {
        let camera = camera(Vec3::new(1.0, 2.0, 3.0), 0.7, -0.4);
        Sight::new(
            &camera,
            Rect::from_min_max(pos2(100.0, 50.0), pos2(900.0, 450.0)),
        )
    }

    fn cut(a: Vec3, b: Vec3) -> Option<[Pos2; 2]> {
        let color = Color32::WHITE;
        sight().cut(&Line {
            ends: [a, b],
            color,
        })
    }

    fn along(p: Pos2, distance: f32) -> Vec3 {
        let At::Ray { from, direction } = sight().at(p) else {
            panic!("not a ray");
        };
        assert!((direction.length() - 1.0).abs() < 1e-5);
        from + direction * distance
    }

    #[test]
    fn what_a_ray_meets_is_drawn_under_the_pointer() {
        let (a, b) = (pos2(130.0, 400.0), pos2(850.0, 60.0));
        let [from, to] = cut(along(a, 3.0), along(b, 40.0)).unwrap();
        assert!(from.distance(a) < 0.1 && to.distance(b) < 0.1);
        // Within reach of the pointer is that many points away.
        let (middle, near) = (pos2(500.0, 250.0), sight().reach(5.0));
        let above = along(middle, 1.0) + sight().up.normalize() * near;
        let [from, to] = cut(along(middle, 1.0), above).unwrap();
        assert!((from.distance(to) - 5.0).abs() < 0.1);
    }

    #[test]
    fn only_the_part_in_front_of_the_camera_is_left_of_a_line() {
        let middle = pos2(500.0, 250.0);
        let behind = along(middle, -5.0);
        assert_eq!(cut(behind, behind + Vec3::X), None);
        // It leaves the picture to the left and never comes back behind it.
        let side = along(pos2(300.0, 250.0), 5.0);
        let [from, to] = cut(side, side - sight().right * 1000.0).unwrap();
        assert!(from.distance(pos2(300.0, 250.0)) < 0.1);
        assert!(to.distance(pos2(100.0, 250.0)) < 0.1, "{to}");
        let [_, end] = cut(side, behind).unwrap();
        assert!(sight().rect.expand(0.1).contains(end), "{end}");
        // A face that reaches behind the camera ends where the picture does.
        let [low, high] = [side - sight().up * 1000.0, side + sight().up * 1000.0];
        let face = sight().face(&[low, high, behind]);
        let edges = sight().rect.expand(0.5);
        assert!(face.len() >= 3 && face.iter().all(|p| edges.contains(*p)));
        assert!(face.iter().any(|p| (p.x - 300.0).abs() < 0.5), "{face:?}");
        // Beside the picture.
        let up = along(pos2(500.0, 20.0), 5.0);
        assert_eq!(cut(up, up + sight().up), None);
    }
}
