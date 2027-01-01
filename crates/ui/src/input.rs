// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which button or text field has the focus, and what the person did with it.

use crate::Rect;
use glam::{Vec2, vec2};
use platform_api::{ControllerButton, ControllerStick, Event, Key, MouseButton};
use std::time::Duration;

/// How long an arrow is held until it repeats, and then the time between two.
const REPEAT_AFTER: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(60);

/// What happened to something that can have the focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Response {
    /// Keys and the controller act on this one. Show it clearly.
    pub is_focused: bool,
    /// The mouse button is down on it.
    pub is_held: bool,
    /// It was clicked, or chosen with Enter, Space or the lower button of the
    /// controller.
    pub is_chosen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Button,
    /// Takes letters, and the left and right keys.
    TextField,
    /// Takes the left and right keys, and those of the controller.
    Steps,
    /// Takes the up and down keys as long as it can go that way. The mouse uses it without
    /// taking the focus away from what someone writes in.
    View {
        up: bool,
        down: bool,
    },
}

/// How far a person wants to go in a view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Travel {
    /// Down, or up if they are negative.
    pub steps: i32,
    pub pages: i32,
    /// To the start (-1) or the end (1).
    pub end: i32,
}

/// A person did this to what has the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Type(char),
    Backspace,
    Delete,
    /// Moves the caret, or changes a value. `selects` takes along what it moves over.
    Move {
        to: Motion,
        selects: bool,
    },
    SelectAll,
    Copy,
    Cut,
    Paste,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Home,
    End,
}

struct Item {
    id: String,
    kind: Kind,
    /// In pixels. The first is all of it, and the second what can be seen.
    rect: Rect,
    seen: Rect,
}

#[derive(Default)]
pub struct Input {
    /// Those of the last whole frame, and those of this one so far, in order.
    items: Vec<Item>,
    next_items: Vec<Item>,
    focus: Option<String>,
    held: Option<String>,
    chosen: Option<String>,
    is_back: bool,
    edits: Vec<Edit>,
    /// In pixels.
    pointer: Vec2,
    /// What is held or was just chosen, and where the button went down on it.
    pressed: Option<(String, Vec2)>,
    /// How far the wheel turned, in pixels.
    pub wheel: f32,
    /// Up (-1) or down (1), where there was nothing more to have the focus.
    pub beyond: f32,
    pub travel: Travel,
    /// The text field with the focus has nothing in it, so it doesn't need Home and End.
    pub is_field_empty: bool,
    /// The focus moved to something that may be out of sight.
    is_moved: bool,
    is_shift_down: bool,
    /// The arrow, Delete or page key that was pressed last and is still held, and when it repeats.
    arrow: Option<(Event, Option<Duration>)>,
    /// Where the left stick of the controller is held, as the button that does the same.
    pushed: Option<ControllerButton>,
}

/// Where a stick is pushed, if that is far enough. `before` holds a little longer, so that
/// a hand that isn't steady moves the focus only once.
fn way(at: Vec2, before: Option<ControllerButton>) -> Option<ControllerButton> {
    use ControllerButton::{Down, Left, Right, Up};
    let along = |button| match button {
        Up => -at.y,
        Down => at.y,
        Left => -at.x,
        _ => at.x,
    };
    if let Some(before) = before
        && along(before) > 0.4
    {
        return Some(before);
    }
    let ways = [Up, Down, Left, Right].into_iter();
    ways.max_by(|a, b| along(*a).total_cmp(&along(*b)))
        .filter(|way| along(*way) > 0.6)
}

impl Input {
    pub fn event(&mut self, event: &Event) {
        if let Event::ControllerStick { stick, x, y } = *event {
            let pushed = way(vec2(x, y), self.pushed);
            if stick == ControllerStick::Left && pushed != self.pushed {
                let before = std::mem::replace(&mut self.pushed, pushed);
                for (button, pressed) in [(before, false), (pushed, true)] {
                    if let Some(button) = button {
                        self.event(&Event::Controller { button, pressed });
                    }
                }
            }
            return;
        }
        if let Some((arrow, pressed)) = arrow(event) {
            if pressed {
                self.arrow = Some((arrow, None));
            } else {
                self.arrow.take_if(|(held, _)| *held == arrow);
            }
        }
        self.act(event);
    }

    pub fn repeat(&mut self, now: Duration) {
        let Some((arrow, next)) = &mut self.arrow else {
            return;
        };
        let at = *next.get_or_insert(now + REPEAT_AFTER);
        if now >= at {
            // Not more often than there are frames.
            *next = Some(now + REPEAT_EVERY);
            let arrow = *arrow;
            self.act(&arrow);
        }
    }

    fn act(&mut self, event: &Event) {
        match *event {
            Event::PointerMoved { x, y } => {
                self.pointer = vec2(x, y);
                // Only when it moves, or it would take the focus from the keys. What
                // is held keeps it, such as a slider.
                if self.held.is_none()
                    && let Some(item) = self.under_pointer()
                    && !matches!(item.kind, Kind::View { .. })
                {
                    self.set_focus(item.id.clone());
                }
            }
            Event::MouseButton {
                button: MouseButton::Left,
                pressed,
            } => {
                let under = self
                    .under_pointer()
                    .map(|item| (item.id.clone(), item.kind));
                if pressed {
                    let id = under.as_ref().map(|(id, _)| id.clone());
                    self.held = id.clone();
                    self.pressed = id.map(|id| (id, self.pointer));
                    if let Some((id, kind)) = under
                        && !matches!(kind, Kind::View { .. })
                    {
                        self.set_focus(id);
                    }
                } else if let Some(held) = self.held.take()
                    && let Some((id, kind)) = under
                    && id == held
                    && kind != Kind::TextField
                {
                    self.chosen = Some(held);
                }
            }
            Event::Key {
                key: Key::Shift,
                pressed,
            } => self.is_shift_down = pressed,
            Event::Key { key, pressed: true } => self.key(key),
            Event::Controller {
                button,
                pressed: true,
            } => match button {
                ControllerButton::Up => self.go(Vec2::NEG_Y),
                ControllerButton::Down => self.go(Vec2::Y),
                ControllerButton::Left if self.has_focus(Kind::Steps) => {
                    self.move_to(Motion::Left);
                }
                ControllerButton::Right if self.has_focus(Kind::Steps) => {
                    self.move_to(Motion::Right);
                }
                ControllerButton::Left => self.go(Vec2::NEG_X),
                ControllerButton::Right => self.go(Vec2::X),
                ControllerButton::South => self.chosen = self.focus.clone(),
                ControllerButton::East => self.is_back = true,
                _ => {}
            },
            Event::Typed(c) if self.is_typing() => self.edits.push(match c {
                '\u{8}' => Edit::Backspace,
                c => Edit::Type(c),
            }),
            Event::Shortcut(letter) if self.is_typing() => match letter {
                'A' => self.edits.push(Edit::SelectAll),
                'C' => self.edits.push(Edit::Copy),
                'X' => self.edits.push(Edit::Cut),
                'V' => self.edits.push(Edit::Paste),
                _ => {}
            },
            Event::Scrolled { dy, .. } => self.wheel += dy,
            Event::FocusLost => {
                self.held = None;
                self.is_shift_down = false;
                self.arrow = None;
                self.pushed = None;
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key) {
        match key {
            Key::Up => self.go(Vec2::NEG_Y),
            Key::Down => self.go(Vec2::Y),
            Key::Left if !self.has_focus(Kind::Button) => self.move_to(Motion::Left),
            Key::Right if !self.has_focus(Kind::Button) => self.move_to(Motion::Right),
            Key::Left => self.go(Vec2::NEG_X),
            Key::Right => self.go(Vec2::X),
            Key::Home if self.needs_ends() => self.move_to(Motion::Home),
            Key::End if self.needs_ends() => self.move_to(Motion::End),
            Key::Home => self.travel.end = -1,
            Key::End => self.travel.end = 1,
            Key::PageUp => self.travel.pages -= 1,
            Key::PageDown => self.travel.pages += 1,
            Key::Delete if self.is_typing() => self.edits.push(Edit::Delete),
            Key::Tab => self.step(if self.is_shift_down { -1 } else { 1 }),
            Key::Enter => self.chosen = self.focus.clone(),
            Key::Space if !self.is_typing() => self.chosen = self.focus.clone(),
            Key::Escape => self.is_back = true,
            _ => {}
        }
    }

    fn needs_ends(&self) -> bool {
        self.is_typing() && !self.is_field_empty
    }

    fn move_to(&mut self, to: Motion) {
        let selects = self.is_shift_down;
        self.edits.push(Edit::Move { to, selects });
    }

    fn focused(&self) -> Option<usize> {
        let id = self.focus.as_ref()?;
        self.items.iter().position(|item| item.id == *id)
    }

    pub fn is_typing(&self) -> bool {
        self.has_focus(Kind::TextField)
    }

    fn has_focus(&self, kind: Kind) -> bool {
        self.focused().is_some_and(|i| self.items[i].kind == kind)
    }

    pub fn is_in_view(&self) -> bool {
        self.focused()
            .is_some_and(|i| matches!(self.items[i].kind, Kind::View { .. }))
    }

    /// Whether the wheel is for the view under the pointer, and not for what is around it.
    pub fn is_over_view(&self) -> bool {
        let kind = self.under_pointer().map(|item| item.kind);
        matches!(kind, Some(Kind::View { up, down }) if up || down)
    }

    /// The last one drawn lies on top.
    fn under_pointer(&self) -> Option<&Item> {
        let inside =
            |rect: &Rect| self.pointer.cmpge(rect.min).all() && self.pointer.cmplt(rect.max).all();
        self.items.iter().rfind(|item| inside(&item.seen))
    }

    pub fn set_focus(&mut self, id: String) {
        if self.focus.as_ref() != Some(&id) {
            self.focus = Some(id);
            // They were meant for the other one.
            self.edits.clear();
        }
    }

    /// To one that may be out of sight.
    pub fn move_focus(&mut self, id: String) {
        self.set_focus(id);
        self.is_moved = true;
    }

    pub fn focus(&self) -> Option<&str> {
        self.focus.as_deref()
    }

    /// To the next one in the order they are drawn in, and around.
    fn step(&mut self, by: isize) {
        let Some(at) = self.focused() else { return };
        let count = self.items.len() as isize;
        let next = (at as isize + by).rem_euclid(count) as usize;
        self.move_focus(self.items[next].id.clone());
    }

    /// To the nearest one on that side. Stays if there is none.
    fn go(&mut self, direction: Vec2) {
        let Some(at) = self.focused() else {
            self.beyond = direction.y;
            return;
        };
        match self.items[at].kind {
            Kind::View { up: true, .. } if direction.y < 0.0 => {
                self.travel.steps -= 1;
                return;
            }
            Kind::View { down: true, .. } if direction.y > 0.0 => {
                self.travel.steps += 1;
                return;
            }
            _ => {}
        }
        let middle = |rect: &Rect| (rect.min + rect.max) / 2.0;
        let from = middle(&self.items[at].rect);
        let distance = |item: &Item| {
            let way = middle(&item.rect) - from;
            let along = way.dot(direction);
            // Straight ahead is better than nearer but to the side.
            (along > 0.5).then(|| along + 2.0 * way.dot(direction.perp()).abs())
        };
        let ahead = self.items.iter().filter_map(|i| Some((distance(i)?, i)));
        if let Some((_, nearest)) = ahead.min_by(|(a, _), (b, _)| a.total_cmp(b)) {
            self.move_focus(nearest.id.clone());
        } else {
            self.beyond = direction.y;
        }
    }

    /// Adds one to this frame. `seen` is the part of `rect` that is in sight. Both
    /// are in pixels.
    pub fn add(&mut self, id: &str, kind: Kind, rect: Rect, seen: Rect) -> Response {
        self.next_items.push(Item {
            id: id.into(),
            kind,
            rect,
            seen,
        });
        let is_this = |other: &Option<String>| other.as_deref() == Some(id);
        Response {
            is_focused: is_this(&self.focus),
            is_held: is_this(&self.held),
            is_chosen: is_this(&self.chosen),
        }
    }

    /// What was typed for the one that has the focus.
    pub fn take_edits(&mut self) -> Vec<Edit> {
        std::mem::take(&mut self.edits)
    }

    pub fn wants_paste(&self) -> bool {
        self.edits.contains(&Edit::Paste)
    }

    pub fn is_shift_down(&self) -> bool {
        self.is_shift_down
    }

    pub fn is_moved(&self) -> bool {
        self.is_moved
    }

    pub fn pointer(&self) -> Vec2 {
        self.pointer
    }

    pub fn pressed_at(&self) -> Option<Vec2> {
        self.pressed.as_ref().map(|(_, at)| *at)
    }

    pub fn is_pressed(&self, id: &str) -> bool {
        self.pressed.as_ref().is_some_and(|(other, _)| other == id)
    }

    pub fn is_back(&self) -> bool {
        self.is_back
    }

    /// Everything that happened has been seen now.
    pub fn end_frame(&mut self) {
        self.items = std::mem::take(&mut self.next_items);
        self.chosen = None;
        self.is_back = false;
        self.edits.clear();
        self.wheel = 0.0;
        self.beyond = 0.0;
        self.travel = Travel::default();
        if self.held.is_none() {
            self.pressed = None;
        }
        // Keys and controllers need somewhere to start.
        self.is_moved = self.focused().is_none();
        if self.is_moved {
            self.focus = self.items.first().map(|item| item.id.clone());
        }
    }
}

/// The press of an arrow, Delete, a page key or a direction of the controller, and whether this event
/// is it or its end.
fn arrow(event: &Event) -> Option<(Event, bool)> {
    use ControllerButton as Pad;
    match *event {
        Event::Key {
            key:
                key @ (Key::Up
                | Key::Down
                | Key::Left
                | Key::Right
                | Key::Delete
                | Key::PageUp
                | Key::PageDown),
            pressed,
        } => Some((Event::Key { key, pressed: true }, pressed)),
        Event::Controller {
            button: button @ (Pad::Up | Pad::Down | Pad::Left | Pad::Right),
            pressed,
        } => {
            let press = Event::Controller {
                button,
                pressed: true,
            };
            Some((press, pressed))
        }
        _ => None,
    }
}
