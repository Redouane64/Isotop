// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which button or text field has the focus, and what the person did with it.

use crate::Rect;
use glam::{Vec2, vec2};
use platform_api::{ControllerButton, Event, Key, MouseButton};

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Type(char),
    Backspace,
    Left,
    Right,
}

struct Item {
    id: String,
    kind: Kind,
    /// What can be seen of it, in pixels.
    rect: Rect,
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
    pointer: Vec2,
    is_shift_down: bool,
}

impl Input {
    pub fn event(&mut self, event: &Event) {
        match *event {
            Event::PointerMoved { x, y } => {
                self.pointer = vec2(x, y);
                // Only when it moves, or it would take the focus from the keys.
                if let Some(id) = self.under_pointer() {
                    self.set_focus(id);
                }
            }
            Event::MouseButton {
                button: MouseButton::Left,
                pressed,
            } => {
                let under = self.under_pointer();
                if pressed {
                    self.held = under.clone();
                    if let Some(id) = under {
                        self.set_focus(id);
                    }
                } else if let Some(held) = self.held.take()
                    && under.as_ref() == Some(&held)
                    && !self.is_typing()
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
                ControllerButton::Left => self.go(Vec2::NEG_X),
                ControllerButton::Right => self.go(Vec2::X),
                ControllerButton::South => self.chosen = self.focus.clone(),
                ControllerButton::East => self.is_back = true,
            },
            Event::Typed(c) if self.is_typing() => self.edits.push(match c {
                '\u{8}' => Edit::Backspace,
                c => Edit::Type(c),
            }),
            Event::FocusLost => {
                self.held = None;
                self.is_shift_down = false;
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key) {
        match key {
            Key::Up => self.go(Vec2::NEG_Y),
            Key::Down => self.go(Vec2::Y),
            Key::Left if self.is_typing() => self.edits.push(Edit::Left),
            Key::Right if self.is_typing() => self.edits.push(Edit::Right),
            Key::Left => self.go(Vec2::NEG_X),
            Key::Right => self.go(Vec2::X),
            Key::Tab => self.step(if self.is_shift_down { -1 } else { 1 }),
            Key::Enter => self.chosen = self.focus.clone(),
            Key::Space if !self.is_typing() => self.chosen = self.focus.clone(),
            Key::Escape => self.is_back = true,
            _ => {}
        }
    }

    fn focused(&self) -> Option<usize> {
        let id = self.focus.as_ref()?;
        self.items.iter().position(|item| item.id == *id)
    }

    fn is_typing(&self) -> bool {
        self.focused()
            .is_some_and(|i| self.items[i].kind == Kind::TextField)
    }

    /// The last one drawn lies on top.
    fn under_pointer(&self) -> Option<String> {
        let inside =
            |rect: &Rect| self.pointer.cmpge(rect.min).all() && self.pointer.cmplt(rect.max).all();
        let item = self.items.iter().rfind(|item| inside(&item.rect))?;
        Some(item.id.clone())
    }

    pub fn set_focus(&mut self, id: String) {
        if self.focus.as_ref() != Some(&id) {
            self.focus = Some(id);
            // They were meant for the other one.
            self.edits.clear();
        }
    }

    /// To the next one in the order they are drawn in, and around.
    fn step(&mut self, by: isize) {
        let Some(at) = self.focused() else { return };
        let count = self.items.len() as isize;
        let next = (at as isize + by).rem_euclid(count) as usize;
        self.set_focus(self.items[next].id.clone());
    }

    /// To the nearest one on that side. Stays if there is none.
    fn go(&mut self, direction: Vec2) {
        let Some(at) = self.focused() else { return };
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
            self.set_focus(nearest.id.clone());
        }
    }

    /// Adds one to this frame. `rect` is what can be seen of it, in pixels.
    pub fn add(&mut self, id: &str, kind: Kind, rect: Rect) -> Response {
        self.next_items.push(Item {
            id: id.into(),
            kind,
            rect,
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

    pub fn is_back(&self) -> bool {
        self.is_back
    }

    /// Everything that happened has been seen now.
    pub fn end_frame(&mut self) {
        self.items = std::mem::take(&mut self.next_items);
        self.chosen = None;
        self.is_back = false;
        self.edits.clear();
        // Keys and controllers need somewhere to start.
        if self.focused().is_none() {
            self.focus = self.items.first().map(|item| item.id.clone());
        }
    }
}
