// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changing a line of text: the caret, what is selected, the clipboard and input methods.

use crate::input::{Edit, Kind, Motion, Response};
use crate::text::{Letters, MAX_CHARS, one_line};
use crate::{Rect, TextStyle, Ui};
use glam::{Vec2, vec2};
use platform_api::{Composing, Window};
use std::ops::Range;
use unicode_bidi::{BidiClass, Direction, bidi_class, get_base_direction};

/// The text field that has the focus. The places are in bytes of its text.
pub(crate) struct Field {
    id: String,
    /// Where the next character goes.
    caret: usize,
    /// The other end of what is selected.
    anchor: usize,
    /// How much of the text is out of sight on the left, in units.
    hidden: f32,
    /// The mouse button went down on it and is still held.
    is_dragged: bool,
}

/// How long a text can get.
#[derive(Clone, Copy)]
struct Most {
    chars: usize,
    bytes: usize,
}

/// What a frame and the window tell each other in [`Ui::exchange`].
#[derive(Default)]
pub(crate) struct Outside {
    /// For the clipboard.
    copied: Option<String>,
    /// From the clipboard.
    pasted: Option<String>,
    composing: Option<Composing>,
    /// The caret went elsewhere, so the window has to end what was composed there.
    is_interrupted: bool,
    /// In pixels.
    pub caret: Option<Rect>,
}

impl Outside {
    fn interrupt(&mut self) {
        self.is_interrupted |= self.composing.take().is_some();
    }
}

impl Field {
    fn selected(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// The game may have changed the text meanwhile.
    fn follow(&mut self, text: &str) {
        self.caret = text.floor_char_boundary(self.caret);
        self.anchor = text.floor_char_boundary(self.anchor);
    }

    fn select(&mut self, range: Range<usize>) {
        (self.anchor, self.caret) = (range.start, range.end);
    }

    /// Puts characters in place of what is selected, as many as there is space for.
    fn insert(&mut self, text: &mut String, new: impl Iterator<Item = char>, most: Most) {
        let selected = self.selected();
        let kept = text.chars().count() - text[selected.clone()].chars().count();
        let mut room = most.bytes.saturating_sub(text.len() - selected.len());
        let fits = |c: &char| {
            let left = room.checked_sub(c.len_utf8());
            room = left.unwrap_or(0);
            left.is_some()
        };
        let new = new.take(most.chars.saturating_sub(kept)).take_while(fits);
        let new: String = new.collect();
        text.replace_range(selected.clone(), &new);
        let end = selected.start + new.len();
        self.select(end..end);
    }

    fn remove(&mut self, text: &mut String, range: Range<usize>) {
        text.replace_range(range.clone(), "");
        self.select(range.start..range.start);
    }

    fn change(&mut self, text: &mut String, edit: Edit, most: Most, outside: &mut Outside) {
        let selected = self.selected();
        match edit {
            Edit::Type(c) => self.insert(text, [c].into_iter(), most),
            Edit::Backspace if selected.is_empty() => {
                // Only the last mark of a letter, so that a wrong one can be typed again.
                let last = text[..self.caret].chars().next_back();
                let start = self.caret - last.map_or(0, char::len_utf8);
                self.remove(text, start..self.caret);
            }
            Edit::Delete if selected.is_empty() => {
                self.remove(text, self.caret..after(text, self.caret));
            }
            Edit::Backspace | Edit::Delete => self.remove(text, selected),
            Edit::Move { to, selects } => {
                self.caret = match to {
                    Motion::Home => 0,
                    Motion::End => text.len(),
                    // To the end of what was selected.
                    Motion::Left if !selects && !selected.is_empty() => selected.start,
                    Motion::Right if !selects && !selected.is_empty() => selected.end,
                    Motion::Left => before(text, self.caret),
                    Motion::Right => after(text, self.caret),
                };
                if !selects {
                    self.anchor = self.caret;
                }
            }
            Edit::SelectAll => self.select(0..text.len()),
            Edit::Copy | Edit::Cut if selected.is_empty() => {}
            Edit::Copy => outside.copied = Some(text[selected].into()),
            Edit::Cut => {
                outside.copied = Some(text[selected.clone()].into());
                self.remove(text, selected);
            }
            Edit::Paste => {
                // What was copied in this frame isn't in the clipboard yet.
                let new = outside.copied.as_ref().or(outside.pasted.as_ref());
                let new = new.map_or("", |new| new.as_str());
                // It can be of any length. Copied lines often end with a break.
                let end = new.char_indices().nth(MAX_CHARS).map_or(new.len(), |c| c.0);
                let new = new[..end].trim_matches(char::is_control);
                // Pasting nothing leaves what is selected.
                if one_line(new).next().is_some() {
                    self.insert(text, one_line(new), most);
                }
            }
        }
    }
}

/// What a text field shows: its text with what an input method is putting together.
struct Shown {
    text: String,
    /// None if the input method shows none.
    caret: Option<usize>,
    selected: Range<usize>,
    composing: Range<usize>,
}

impl Shown {
    fn new(text: &str, field: Option<&Field>, composing: Option<&Composing>) -> Self {
        let mut shown = Self {
            text: text.into(),
            caret: field.map(|field| field.caret),
            selected: field.map_or(0..0, Field::selected),
            composing: 0..0,
        };
        let (Some(field), Some(Composing { text, active })) = (field, composing) else {
            return shown;
        };
        // It will replace what is selected.
        let selected = field.selected();
        let start = selected.start;
        shown.text.replace_range(selected, text);
        shown.composing = start..start + text.len();
        let place = |at: usize| start + text.floor_char_boundary(at);
        let active = active.as_ref();
        shown.caret = active.map(|active| place(active.end));
        shown.selected = active.map_or(0..0, |active| place(active.start)..place(active.end));
        shown
    }
}

impl Ui {
    /// Call this once before each frame, so that text fields can copy, paste and work
    /// with input methods.
    pub fn exchange(&mut self, window: &mut dyn Window) {
        let outside = &mut self.outside;
        if let Some(copied) = outside.copied.take() {
            window.set_clipboard(&copied);
        }
        // Asking for it can take a moment, so only when someone pastes.
        outside.pasted = match self.input.wants_paste() {
            true => window.clipboard(),
            false => None,
        };
        let is_interrupted = std::mem::take(&mut outside.is_interrupted);
        let caret = outside.caret.filter(|_| !is_interrupted);
        let caret = caret.map(|Rect { min, max }| [min.x, min.y, max.x, max.y]);
        window.set_caret(caret);
        outside.composing = window.composing().map(|composing| {
            // More would only cost time.
            let end = composing.text.floor_char_boundary(MAX_CHARS);
            Composing {
                text: composing.text[..end].into(),
                ..composing
            }
        });
    }

    /// Whether a text field had the focus in the last frame, and so gets what people type.
    pub fn is_typing(&self) -> bool {
        self.input.is_typing()
    }

    /// Puts the caret at the end of the text field with the focus, such as after the game
    /// has changed its text.
    pub fn move_caret_to_end(&mut self) {
        if let Some(field) = &mut self.field {
            // `follow` knows where the text ends.
            field.select(usize::MAX..usize::MAX);
        }
    }

    /// Whether an input method is putting something together. [`Ui::edited_text`] shows it,
    /// but it is not part of the text yet.
    pub fn is_composing(&self) -> bool {
        self.field.is_some() && self.outside.composing.is_some()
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
        let most = Most {
            chars: max_chars,
            bytes: usize::MAX,
        };
        self.change_text(id, rect, text, most)
    }

    /// The same for a text that can only have so many bytes, such as one for a packet.
    pub fn interact_short_text(
        &mut self,
        id: &str,
        rect: Rect,
        text: &mut String,
        max_bytes: usize,
    ) -> Response {
        let most = Most {
            chars: usize::MAX,
            bytes: max_bytes,
        };
        self.change_text(id, rect, text, most)
    }

    fn change_text(&mut self, id: &str, rect: Rect, text: &mut String, most: Most) -> Response {
        let response = self.add(id, Kind::TextField, rect);
        let is_new = self.field.as_ref().is_none_or(|field| field.id != id);
        if response.is_focused {
            if is_new {
                self.outside.interrupt();
                self.field = Some(Field {
                    id: id.into(),
                    caret: text.len(),
                    anchor: text.len(),
                    hidden: 0.0,
                    is_dragged: false,
                });
            }
            if let Some(field) = &mut self.field {
                field.follow(text);
                for edit in self.input.take_edits() {
                    field.change(text, edit, most, &mut self.outside);
                }
                self.input.is_field_empty = text.is_empty();
            }
        } else if !is_new {
            self.field = None;
        }
        response
    }

    /// Draws the line of [`Ui::interact_text`], with the caret and what is selected if it
    /// has the focus. The mouse can select there.
    pub fn edited_text(&mut self, id: &str, rect: Rect, text: &str, style: &TextStyle) {
        let mut field = self.field.take_if(|field| field.id == id);
        let letters = self.letters(style);
        let height = self.measure(text, style, f32::INFINITY).y;
        let inner = rect.place(vec2(0.5, 0.5), vec2(rect.size().x, height));
        if let Some(field) = &mut field {
            field.follow(text);
            self.point_in(field, inner, text, letters);
        }
        let shown = Shown::new(text, field.as_ref(), self.outside.composing.as_ref());

        let caret = shown.caret.unwrap_or(shown.composing.end);
        let at = self.shaper.caret(&shown.text, caret, letters) / self.scale;
        let width = self.measure(&shown.text, style, f32::INFINITY).x;
        // What doesn't fit, with the place for the caret at the end.
        let too_much = width + 1.0 - inner.size().x;
        let is_rtl = get_base_direction(shown.text.as_str()) == Direction::Rtl;
        let hidden = match &field {
            _ if too_much <= 0.0 && is_rtl => too_much,
            _ if too_much <= 0.0 => 0.0,
            // Moves only as far as it must to keep the caret in sight.
            Some(field) => {
                let hidden = field.hidden.min(at).max(at + 1.0 - inner.size().x);
                hidden.min(too_much).max(0.0)
            }
            None if is_rtl => too_much,
            None => 0.0,
        };
        let start = inner.min - vec2(hidden, 0.0);
        let [selected, composing] = [&shown.selected, &shown.composing]
            .map(|part| self.shaper.sides(&shown.text, part, letters));
        let scale = self.scale;
        // From the top of the line, of all letters between two sides.
        let part = |(left, right): (f32, f32), top: f32, height: f32| {
            let min = start + vec2(left / scale, top);
            Rect::new(min, vec2((right - left) / scale, height))
        };
        let [r, g, b, a] = style.color;
        self.clip(rect, |ui| {
            for sides in selected {
                ui.fill(part(sides, 0.0, height), [r, g, b, a / 3]);
            }
            ui.text(Rect::new(start, Vec2::INFINITY), &shown.text, style);
            for sides in composing {
                ui.fill(part(sides, height - 1.0, 1.0), style.color);
            }
            if field.is_some() {
                let caret = Rect::new(start + vec2(at, 0.0), vec2(1.0, height));
                if shown.caret.is_some() {
                    ui.fill(caret, style.color);
                }
                // Also without one, input methods need a place for their choices.
                ui.outside.caret = Some(ui.to_pixels(caret));
            }
        });
        if let Some(mut field) = field {
            field.hidden = hidden;
            self.field = Some(field);
        }
    }

    /// Moves the caret to where the mouse button went down, and selects up to where the
    /// pointer is now.
    fn point_in(&mut self, field: &mut Field, line: Rect, text: &str, letters: Letters) {
        let drag = self.drag().filter(|_| self.input.is_pressed(&field.id));
        let Some([from, to]) = drag else {
            field.is_dragged = false;
            return;
        };
        let place = |at: Vec2| {
            let x = (at.x - line.min.x + field.hidden) * self.scale;
            self.shaper.place_at(text, x, letters)
        };
        let (from, to) = (place(from), place(to));
        if !field.is_dragged {
            field.is_dragged = true;
            self.outside.interrupt();
            if !self.input.is_shift_down() {
                field.anchor = from;
            }
        }
        field.caret = to;
    }
}

/// The start of the letter before this place. Its marks belong to it.
fn before(text: &str, mut at: usize) -> usize {
    for c in text[..at].chars().rev() {
        at -= c.len_utf8();
        if !is_mark(c) {
            break;
        }
    }
    at
}

/// The end of the letter after this place, with its marks.
fn after(text: &str, at: usize) -> usize {
    let mut rest = text[at..].chars();
    let first = rest.next().map_or(0, char::len_utf8);
    let marks = rest.take_while(|c| is_mark(*c));
    at + first + marks.map(char::len_utf8).sum::<usize>()
}

fn is_mark(c: char) -> bool {
    bidi_class(c) == BidiClass::NSM
}
