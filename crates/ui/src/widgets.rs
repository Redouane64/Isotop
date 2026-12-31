// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Buttons and text fields. A game that wants others draws them itself and asks
//! `Ui::interact` what happens to them.

use crate::input::{Edit, Kind, Response};
use crate::{Align, Color, Rect, TextStyle, Ui};
use glam::{Vec2, vec2};
use platform_api::Event;
use std::time::Duration;
use unicode_bidi::{BidiClass, Direction, bidi_class, get_base_direction};

const FILL: Color = [32, 36, 44, 230];
const FOCUS: Color = [217, 153, 51, 255];
const HELD: Color = [255, 200, 110, 255];
const DARK_TEXT: Color = [16, 16, 16, 255];
const PADDING: f32 = 8.0;

impl Ui {
    /// Tells buttons and text fields about the mouse, keys and the controller.
    /// Pass every event that is not for something else, such as walking.
    pub fn event(&mut self, event: &Event) {
        self.input.event(event);
    }

    /// Lets the focus move on while the stick of a controller is held. Call it before
    /// each frame, with a time that only moves forward. Without it, the stick moves the
    /// focus once for each push.
    pub fn repeat(&mut self, now: Duration) {
        self.input.repeat(now);
    }

    /// Makes a box something that can have the focus, and says what happened to
    /// it since the last frame. `id` stays the same from frame to frame, and
    /// nothing else on the screen has the same one.
    ///
    /// Tab and the arrow keys, the pointer and the controller move the focus.
    pub fn interact(&mut self, id: &str, rect: Rect) -> Response {
        self.add(id, Kind::Button, rect)
    }

    /// Whether Escape or the right button of a controller asked to go back since
    /// the last frame.
    pub fn is_back(&self) -> bool {
        self.input.is_back()
    }

    /// Moves the focus, such as to the text field of a chat that just opened.
    pub fn set_focus(&mut self, id: &str) {
        self.input.move_focus(id.into());
    }

    /// The id of what has the focus.
    pub fn focus(&self) -> Option<&str> {
        self.input.focus()
    }

    /// Like [`Ui::interact`], for something with a value, such as a slider: the left
    /// and right keys don't move the focus. Also returns how often right was pressed
    /// since the last frame, less how often left was.
    pub fn interact_steps(&mut self, id: &str, rect: Rect) -> (Response, i32) {
        let response = self.add(id, Kind::Steps, rect);
        let mut steps = 0;
        if response.is_focused {
            for edit in self.input.take_edits() {
                match edit {
                    Edit::Left => steps -= 1,
                    Edit::Right => steps += 1,
                    Edit::Type(_) | Edit::Backspace => {}
                }
            }
        }
        (response, steps)
    }

    /// Where the mouse button went down on what is held or was just clicked, and
    /// where the pointer is now.
    pub fn drag(&self) -> Option<[Vec2; 2]> {
        let from = self.input.pressed_at()?;
        Some([from, self.input.pointer()].map(|at| at / self.scale))
    }

    /// Returns whether it was clicked or chosen.
    pub fn button(&mut self, id: &str, rect: Rect, label: &str) -> bool {
        let response = self.interact(id, rect);
        let (fill, color) = match response {
            Response { is_held: true, .. } => (HELD, DARK_TEXT),
            Response {
                is_focused: true, ..
            } => (FOCUS, DARK_TEXT),
            _ => (FILL, [255; 4]),
        };
        self.fill(rect, fill);
        let style = TextStyle {
            color,
            align: Align::Center,
            ..Default::default()
        };
        let area = rect.shrink(PADDING);
        let height = self.measure(label, &style, area.size().x).y;
        let area = rect.place(vec2(0.5, 0.5), vec2(area.size().x, height));
        self.clip(rect, |ui| ui.text(area, label, &style));
        response.is_chosen
    }

    /// One line that the person can change, of at most `max_chars` characters.
    /// Returns whether Enter was pressed.
    pub fn text_field(
        &mut self,
        id: &str,
        rect: Rect,
        text: &mut String,
        max_chars: usize,
    ) -> bool {
        let response = self.interact_text(id, rect, text, max_chars);
        self.fill(rect, FILL);
        let border = if response.is_focused { FOCUS } else { FILL };
        self.frame(rect, 1.0, border);
        self.edited_text(id, rect.shrink(PADDING), text, &TextStyle::default());
        response.is_chosen
    }

    /// Lets the person change a line of text in this box, but draws nothing. It was
    /// chosen if Enter was pressed.
    pub fn interact_text(
        &mut self,
        id: &str,
        rect: Rect,
        text: &mut String,
        max_chars: usize,
    ) -> Response {
        let response = self.add(id, Kind::TextField, rect);
        let is_new = self.caret.as_ref().is_none_or(|(other, _)| other != id);
        if response.is_focused {
            let at = match &self.caret {
                Some((_, at)) if !is_new => *at,
                _ => text.len(),
            };
            // The game may have changed the text meanwhile.
            let mut at = text.floor_char_boundary(at);
            for edit in self.input.take_edits() {
                change(text, &mut at, edit, max_chars);
            }
            self.caret = Some((id.into(), at));
        } else if !is_new {
            self.caret = None;
        }
        response
    }

    /// Draws the line of [`Ui::interact_text`], with the caret if it has the focus.
    pub fn edited_text(&mut self, id: &str, rect: Rect, text: &str, style: &TextStyle) {
        let caret = match &self.caret {
            Some((focused, at)) if focused == id => Some(text.floor_char_boundary(*at)),
            _ => None,
        };
        let size = self.measure(text, style, f32::INFINITY);
        let inner = rect.place(vec2(0.5, 0.5), vec2(rect.size().x, size.y));
        let at = caret.unwrap_or(0);
        let at = self.shaper.caret(text, at, self.text_size(style)) / self.scale;
        // Keeps the caret in sight if the text is too long. Otherwise, text from
        // right to left starts on the right.
        let mut hidden = (at + 1.0 - inner.size().x).max(0.0);
        if get_base_direction(text) == Direction::Rtl {
            hidden = hidden.min(size.x + 1.0 - inner.size().x);
        }
        let start = inner.min - vec2(hidden, 0.0);
        self.clip(rect, |ui| {
            ui.text(Rect::new(start, Vec2::INFINITY), text, style);
            if caret.is_some() {
                let caret = Rect::new(start + vec2(at, 0.0), vec2(1.0, size.y));
                ui.fill(caret, style.color);
            }
        });
    }

    fn add(&mut self, id: &str, kind: Kind, rect: Rect) -> Response {
        let pixels = self.to_pixels(rect);
        let response = self.input.add(id, kind, pixels, pixels.overlap(&self.clip));
        if response.is_focused && self.input.is_moved() {
            self.wanted = Some(rect);
        }
        response
    }
}

/// Changes text at the caret, which stays between two characters.
fn change(text: &mut String, caret: &mut usize, edit: Edit, max_chars: usize) {
    let before = text[..*caret].chars().next_back();
    match edit {
        Edit::Type(c) => {
            if text.chars().count() < max_chars {
                text.insert(*caret, c);
                *caret += c.len_utf8();
            }
        }
        Edit::Backspace => {
            if let Some(c) = before {
                *caret -= c.len_utf8();
                text.remove(*caret);
            }
        }
        // Over a letter together with its marks.
        Edit::Left => {
            for c in text[..*caret].chars().rev() {
                *caret -= c.len_utf8();
                if !is_mark(c) {
                    break;
                }
            }
        }
        Edit::Right => {
            let mut rest = text[*caret..].chars();
            *caret += rest.next().map_or(0, char::len_utf8);
            let marks = rest.take_while(|c| is_mark(*c));
            *caret += marks.map(char::len_utf8).sum::<usize>();
        }
    }
}

fn is_mark(c: char) -> bool {
    bidi_class(c) == BidiClass::NSM
}
