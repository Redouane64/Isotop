// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The field with the text of a file, and the numbers of its lines.

use crate::colors::Colors;
use editor_api::egui::text::{CCursor, CCursorRange, CharIndex};
use editor_api::egui::text_edit::TextEditState;
use editor_api::egui::{
    Align, Align2, Frame, Galley, Id, Key, Margin, Modifiers, Pos2, Rangef, Rect, ScrollArea,
    Sense, TextBuffer, TextEdit, TextStyle, Ui, pos2, vec2,
};
use std::any::TypeId;
use std::ops::Range;

/// At both sides of the numbers.
const GAP: f32 = 8.0;
/// Keeps the text in its place while the first lines are written.
const MIN_DIGITS: usize = 3;
const INDENT: &str = "    ";

/// `id` is that of the field, which remembers the cursor and what can be taken back.
/// Fills the rest of `ui`, and goes to `line` if there is one. Returns whether someone pressed
/// Ctrl+S in it.
pub(crate) fn text(
    ui: &mut Ui,
    colors: &mut Colors,
    file: &str,
    id: Id,
    text: &mut dyn TextBuffer,
    line: Option<usize>,
) -> bool {
    let start = line.map(|line| CCursor::new(start_of(text.as_str(), line)));
    if let Some(start) = start {
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::one(start)));
        state.store(ui.ctx(), id);
    }
    let font = TextStyle::Monospace.resolve(ui.style());
    let digit = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
    let count = text.as_str().matches('\n').count() + 1;
    let digits = count.to_string().len().max(MIN_DIGITS);
    let size = vec2(digits as f32 * digit + 2.0 * GAP, ui.available_height());
    let place = ui.available_rect_before_wrap();
    ui.painter()
        .rect_filled(place, 0.0, ui.visuals().extreme_bg_color);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        // Beside what scrolls, so that the numbers stay when it moves sideways.
        let (numbers, _) = ui.allocate_exact_size(size, Sense::hover());
        let area = ScrollArea::both().id_salt(("area", id)).auto_shrink(false);
        let area = area.show(ui, |ui| {
            let mut layout = |ui: &Ui, text: &dyn TextBuffer, _: f32| {
                let job = colors.layout(ui, file, text.as_str());
                ui.fonts_mut(|fonts| fonts.layout_job(job))
            };
            let field = TextEdit::multiline(text)
                .id(id)
                .code_editor()
                .layouter(&mut layout)
                .frame(Frame::NONE.inner_margin(Margin::symmetric(0, 4)))
                .desired_width(f32::INFINITY)
                // A click below the last line counts too.
                .min_size(vec2(0.0, size.y));
            let field = field.show(ui);
            if let Some(start) = start {
                // Not earlier, because the field gives it up after a click outside of it.
                field.response.request_focus();
                let at = field.galley.pos_from_cursor(start);
                let at = at.translate(field.galley_pos.to_vec2());
                ui.scroll_to_rect(at, Some(Align::Center));
            }
            draw_numbers(ui, numbers, &field.galley, field.galley_pos);
            field.response.has_focus()
        });
        area.inner && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::S))
    })
    .inner
}

/// Of the lines that can be seen.
fn draw_numbers(ui: &Ui, place: Rect, galley: &Galley, at: Pos2) {
    let font = TextStyle::Monospace.resolve(ui.style());
    let color = ui.visuals().weak_text_color();
    let painter = ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(place);
    for (i, row) in galley.rows.iter().enumerate() {
        let row = row.rect().translate(at.to_vec2());
        if place
            .y_range()
            .intersects(Rangef::new(row.top(), row.bottom()))
        {
            let at = pos2(place.right() - GAP, row.top());
            painter.text(at, Align2::RIGHT_TOP, i + 1, font.clone(), color);
        }
    }
}

/// Where a line begins, in characters. Lines count from 1. The last one if there are fewer.
fn start_of(text: &str, line: usize) -> usize {
    let lines = text.split_inclusive('\n').take(line.saturating_sub(1));
    lines.map(|line| line.chars().count()).sum()
}

/// A text in which Enter keeps the indent of the line, and Tab writes spaces.
pub(crate) struct Code<'a>(pub &'a mut String);

impl TextBuffer for Code<'_> {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        self.0
    }

    fn insert_text(&mut self, text: &str, at: CharIndex) -> usize {
        match text {
            // This is how egui writes these two keys.
            "\n" => {
                let before: String = self.0.chars().take(at.0).collect();
                let line = before.rsplit('\n').next().unwrap_or_default();
                let indent = line.chars().take_while(|c| matches!(c, ' ' | '\t'));
                let text: String = "\n".chars().chain(indent).collect();
                self.0.insert_text(&text, at)
            }
            // In the way that the file does it already.
            "\t" if !self.0.contains("\n\t") => self.0.insert_text(INDENT, at),
            _ => self.0.insert_text(text, at),
        }
    }

    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        self.0.delete_char_range(range);
    }

    /// For Ctrl+Z, which must bring back exactly what was there.
    fn replace_with(&mut self, text: &str) {
        text.clone_into(self.0);
    }

    fn type_id(&self) -> TypeId {
        TypeId::of::<Code<'static>>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_begins_after_the_ones_before() {
        for (line, start) in [(0, 0), (1, 0), (2, 3), (3, 4), (9, 5)] {
            assert_eq!(start_of("äb\n\nc", line), start, "{line}");
        }
    }

    #[test]
    fn enter_keeps_the_indent_and_tab_writes_spaces() {
        let mut text = String::from("if ä then\n    b()c");
        let mut code = Code(&mut text);
        assert_eq!(code.insert_text("\n", CharIndex(17)), 5);
        assert_eq!(code.as_str(), "if ä then\n    b()\n    c");
        assert_eq!(code.insert_text("\t", CharIndex(0)), 4);
        assert!(code.as_str().starts_with("    if ä"));
        // Only as far as the cursor is.
        code.replace_with("    a");
        code.insert_text("\n", CharIndex(2));
        assert_eq!(code.as_str(), "  \n    a");
        code.replace_with("a\n\tb");
        assert_eq!(code.insert_text("\t", CharIndex(4)), 1);
        code.replace_with("\t");
        assert_eq!(code.as_str(), "\t");
    }
}
