// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws one row of the panel Files, like those of the panel Entities.

use crate::tree::{Row, What};
use editor_api::Icon;
use editor_api::egui::text::{CCursor, CCursorRange};
use editor_api::egui::{
    Align2, Color32, FontId, Id, Key, Rect, Response, Role, Sense, StrokeKind, TextEdit, TextStyle,
    TextWrapMode, Ui, WidgetInfo, WidgetText, pos2, vec2,
};

pub const HEIGHT: f32 = 22.0;
const ICON: f32 = 14.0;
/// Of the dot of a file with something that is not saved.
const DOT: f32 = 3.5;
const STEP: f32 = 14.0;
const ARROW: f32 = 15.0;
const MAX_NAME: usize = 64;

fn text_start(place: Rect, depth: usize) -> f32 {
    place.left() + 4.0 + STEP * depth as f32 + ARROW + ICON + 5.0
}

fn draw_icon(ui: &Ui, place: Rect, left: f32, icon: Icon, color: Color32) {
    let at = pos2(left + ICON / 2.0, place.center().y);
    let font = Icon::font(ICON);
    ui.painter()
        .text(at, Align2::CENTER_CENTER, icon.letter(), font, color);
}

pub fn row(ui: &mut Ui, row: &Row, is_shown: bool, is_unsaved: bool) -> Response {
    let (_, place) = ui.allocate_space(vec2(ui.available_width(), HEIGHT));
    let id = Id::unique(("files", &row.id, row.depth));
    let response = ui.interact(place, id, Sense::click());
    // The tab of a file has its short name.
    let label = match is_unsaved {
        true => format!("{} (not saved)", row.id),
        false => row.id.clone(),
    };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_shown, &label));
    let response = response.on_hover_ui(|ui| {
        ui.label(&row.hint);
        if is_unsaved {
            ui.label("Something in it is not saved");
        }
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    let visuals = ui.style().interact_selectable(&response, is_shown);
    if is_shown || response.hovered() || response.has_focus() || response.context_menu_opened() {
        ui.painter().rect(
            place,
            2.0,
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            StrokeKind::Inside,
        );
    }
    let weak = ui.visuals().weak_text_color();
    let mut left = place.left() + 4.0 + STEP * row.depth as f32;
    if let What::Folder { is_open, .. } = row.what {
        let arrow = match is_open {
            true => Icon::ChevronDown,
            false => Icon::ChevronRight,
        };
        draw_icon(ui, place, left - 1.0, arrow, weak);
    }
    left += ARROW;
    draw_icon(ui, place, left, row.icon, row.color);

    let mut right = place.right() - 10.0;
    if is_unsaved {
        let at = pos2(right - DOT, place.center().y);
        let color = ui.visuals().strong_text_color();
        ui.painter().circle_filled(at, DOT, color);
        right -= 2.0 * DOT + 6.0;
    }
    let left = text_start(place, row.depth);
    let body = TextStyle::Body.resolve(ui.style());
    let color = visuals.text_color();
    let name = WidgetText::from(row.name);
    let name = name.into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, body.clone());
    let mut width = name.size().x;
    if !row.note.is_empty() {
        let font = FontId::proportional(body.size - 2.0);
        let note = ui.painter().layout_no_wrap(row.note.clone(), font, weak);
        // The name is more important.
        if left + width + 8.0 + note.size().x <= right {
            let size = note.size();
            let at = pos2(right - size.x, place.center().y - size.y / 2.0);
            ui.painter().galley(at, note, weak);
        }
    }
    width = width.min(right - left).max(0.0);
    let name = WidgetText::from(row.name);
    let name = name.into_galley(ui, Some(TextWrapMode::Truncate), width + 0.5, body);
    let at = pos2(left, place.center().y - name.size().y / 2.0);
    ui.painter().galley(at, name, color);
    response
}

/// A new name that someone writes into the row of a file.
pub struct Edit {
    pub file: String,
    /// The name is for a copy. Its row is below that of the file.
    pub is_copy: bool,
    /// Without the ending, which stays.
    name: String,
    /// The next frame puts the cursor into it.
    wants_cursor: bool,
}

pub enum Written {
    /// The file that gets this name.
    Done(String),
    Cancelled,
}

/// The folder with `/` at its end, the name, and the ending with its dot.
fn split(file: &str) -> (&str, &str, &str) {
    let start = file.rfind('/').map_or(0, |slash| slash + 1);
    let end = match file.rfind('.') {
        Some(dot) if dot > start => dot,
        _ => file.len(),
    };
    (&file[..start], &file[start..end], &file[end..])
}

impl Edit {
    pub fn new(file: &str, is_copy: bool, is_taken: impl Fn(&str) -> bool) -> Self {
        let (folder, name, ending) = split(file);
        let name = match is_copy {
            false => name.into(),
            true => {
                let mut names = (2..).map(|i| format!("{name}-{i}"));
                let is_free = |name: &String| !is_taken(&format!("{folder}{name}{ending}"));
                names.find(is_free).unwrap_or_default()
            }
        };
        Self {
            file: file.into(),
            is_copy,
            name,
            wants_cursor: true,
        }
    }

    /// People can repair the name.
    pub fn try_again(&mut self) {
        self.wants_cursor = true;
    }

    /// Instead of the row, or below it for a copy.
    pub fn draw(&mut self, ui: &mut Ui, row: &Row) -> Option<Written> {
        let (_, place) = ui.allocate_space(vec2(ui.available_width(), HEIGHT));
        draw_icon(
            ui,
            place,
            text_start(place, row.depth) - ICON - 5.0,
            row.icon,
            row.color,
        );
        let (folder, _, ending) = split(&self.file);
        let font = TextStyle::Body.resolve(ui.style());
        let weak = ui.visuals().weak_text_color();
        let after = ui.painter().layout_no_wrap(ending.into(), font, weak);
        let end = place.right() - 10.0 - after.size().x;
        let at = pos2(end, place.center().y - after.size().y / 2.0);
        ui.painter().galley(at, after, weak);

        let left = text_start(place, row.depth) - 4.0;
        let field = Rect::from_min_max(pos2(left, place.top()), pos2(end - 4.0, place.bottom()));
        let id = Id::unique("files new name");
        let name = TextEdit::singleline(&mut self.name)
            .id(id)
            .char_limit(MAX_NAME)
            .margin(vec2(4.0, 2.0));
        let hint = match self.is_copy {
            true => "The name of the copy. Enter makes it, and Escape cancels.",
            false => "The new name. Enter renames the file, and Escape cancels.",
        };
        let response = ui.put(field, name).on_hover_text(hint);
        if std::mem::take(&mut self.wants_cursor) {
            response.request_focus();
            response.scroll_to_me(None);
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let end = CCursor::new(self.name.chars().count());
            let all = CCursorRange::two(CCursor::new(0), end);
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
            ui.ctx().request_repaint();
            return None;
        }
        if !response.lost_focus() {
            return None;
        }
        let name = self.name.trim();
        let to = format!(
            "{folder}{}{ending}",
            name.strip_suffix(ending).unwrap_or(name)
        );
        let has_entered = ui.input(|input| input.key_pressed(Key::Enter));
        Some(match has_entered && !name.is_empty() && to != self.file {
            true => Written::Done(to),
            false => Written::Cancelled,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_gets_a_free_name() {
        let taken = ["menus/a-2.toml", "menus/a-3.toml"];
        let copy = Edit::new("menus/a.toml", true, |file| taken.contains(&file));
        assert_eq!(copy.name, "a-4");
        assert_eq!(split("scripts/a.b.c"), ("scripts/", "a.b", ".c"));
        assert_eq!(split("a.b/c"), ("a.b/", "c", ""));
    }
}
