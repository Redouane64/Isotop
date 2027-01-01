// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Buttons, and the look of text fields. A game that wants others draws them itself and asks
//! `Ui::interact` what happens to them.

use crate::input::{Edit, Kind, Motion, Response};
use crate::{Align, Color, Rect, TextStyle, Ui};
use glam::{Vec2, vec2};
use platform_api::Event;
use std::time::Duration;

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

    /// Lets an arrow or a direction of the controller act again and again while it is
    /// held, and the stick too. Call it once before each frame, with a clock that starts anywhere.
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
                    Edit::Move {
                        to: Motion::Left, ..
                    } => steps -= 1,
                    Edit::Move {
                        to: Motion::Right, ..
                    } => steps += 1,
                    _ => {}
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

    /// Returns whether it was clicked or chosen. A label that is too long for the box
    /// goes on in another line, and shrinks if there is no place for that.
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
        // A long one may come closer to the edge above and below, before it shrinks.
        let style = self.fit(vec2(area.size().x, rect.size().y), label, &style);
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

    pub(crate) fn add(&mut self, id: &str, kind: Kind, rect: Rect) -> Response {
        let pixels = self.to_pixels(rect);
        let response = self.input.add(id, kind, pixels, pixels.overlap(&self.clip));
        if response.is_focused && self.input.is_moved() {
            self.wanted = Some(rect);
        }
        response
    }
}
