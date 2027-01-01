// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The texts of the project that are open, each in a tab beside the 3D view.

use super::*;
use ui_egui::Icon;
use ui_egui::egui::{
    Color32, FontId, PointerButton, Popup, Rect, Response, Role, TextStyle, TextWrapMode,
    WidgetInfo, WidgetText, pos2, vec2,
};

const MAP: &str = "3D view";
/// As high as the tabs of the panels.
const HEIGHT: f32 = 24.0;
const CROSS: f32 = 12.0;
const MARGIN: f32 = 8.0;
/// Of a name. A longer one is cut off.
const LONGEST: f32 = 200.0;
/// For the button that lists the files, if their tabs don't fit.
const LIST: f32 = 24.0;
/// So many open again with the project.
const MAX_KEPT: usize = 50;

#[derive(Default)]
pub struct Tabs {
    files: Vec<Tab>,
    /// The one in front of the 3D view.
    shown: Option<usize>,
    /// Another one is in front since the last frame, which perhaps has to scroll to it.
    is_new: bool,
}

struct Tab {
    file: String,
    /// What shows it, by its number in `FileEditors`.
    editor: usize,
}

/// What people did with the tabs.
enum Click {
    Show(Option<usize>),
    Close(usize),
}

impl Tabs {
    /// Those that were open when the project was closed, behind the 3D view. Files that are
    /// gone are left out.
    pub fn again(names: &[String], project: &Project, editors: &FileEditors) -> Self {
        let mut tabs = Self::default();
        let Ok(files) = project.text_files() else {
            return tabs;
        };
        let files: HashSet<String> = files.keys().map(|file| file.to_string()).collect();
        for name in names.iter().filter(|name| files.contains(*name)) {
            if let Some(editor) = editors.0.iter().position(|editor| editor.can_show(name)) {
                tabs.open(name, editor);
            }
        }
        tabs.show_map();
        tabs
    }

    /// What `again` needs.
    pub fn names(&self) -> Vec<String> {
        let files = self.files.iter().take(MAX_KEPT);
        files.map(|tab| tab.file.clone()).collect()
    }

    fn position(&self, file: &str) -> Option<usize> {
        self.files.iter().position(|tab| tab.file == file)
    }

    pub fn open(&mut self, file: &str, editor: usize) {
        self.shown = Some(self.position(file).unwrap_or_else(|| {
            let file = file.into();
            self.files.push(Tab { file, editor });
            self.files.len() - 1
        }));
        self.is_new = true;
    }

    /// The file in front of the 3D view, and what shows it.
    pub fn shown(&self) -> Option<(&str, usize)> {
        let tab = &self.files[self.shown?];
        Some((&tab.file, tab.editor))
    }

    pub fn show_map(&mut self) {
        self.shown = None;
    }

    pub fn close(&mut self, file: &str) {
        let Some(i) = self.position(file) else {
            return;
        };
        self.files.remove(i);
        self.shown = match self.shown {
            Some(shown) if shown > i => Some(shown - 1),
            // Its neighbour, or the 3D view after the last one.
            Some(shown) if shown == i => self.files.len().checked_sub(1).map(|last| last.min(i)),
            shown => shown,
        };
    }

    pub fn rename(&mut self, file: &str, to: &str) {
        if file == to || self.position(file).is_none() {
            return;
        }
        // One of a file that was deleted before.
        self.close(to);
        if let Some(i) = self.position(file) {
            self.files[i].file = to.into();
        }
    }

    /// The name of a file, with as much of its folders as it takes to tell it from the others.
    fn title(&self, file: &str) -> String {
        let is_same = |other: &str, end: &str| {
            let before = other.strip_suffix(end);
            other != file && before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
        };
        let ends = file.rmatch_indices('/').map(|(at, _)| &file[at + 1..]);
        let mut ends = ends.chain([file]);
        let end = ends.find(|end| !self.files.iter().any(|tab| is_same(&tab.file, end)));
        end.unwrap_or(file).into()
    }

    /// Nothing if no file is open.
    pub fn bar(&mut self, ui: &mut egui::Ui, unsaved: &[String], asks: &mut Vec<Ask>) {
        if self.files.is_empty() {
            return;
        }
        let bar = Panel::top("files")
            .exact_size(HEIGHT)
            .frame(egui::Frame::new().fill(ui.visuals().extreme_bg_color))
            .show_separator_line(false);
        let mut clicked = None;
        bar.show(ui, |ui| {
            let line = ui.visuals().widgets.noninteractive.bg_stroke;
            let all = ui.max_rect();
            ui.painter().hline(all.x_range(), all.bottom() - 0.5, line);
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().interact_size.y = HEIGHT;
            ui.horizontal(|ui| clicked = self.all(ui, unsaved));
        });
        self.is_new = false;
        match clicked {
            Some(Click::Show(tab)) => (self.shown, self.is_new) = (tab, true),
            Some(Click::Close(tab)) => asks.push(Ask::CloseFile(self.files[tab].file.clone())),
            None => return,
        }
        ui.ctx().request_repaint();
    }

    fn all(&self, ui: &mut egui::Ui, unsaved: &[String]) -> Option<Click> {
        let mut clicked = None;
        // It always stays in sight.
        let map = tab(ui, MAP, "Shows the map again", self.shown.is_none(), None);
        if map.0.clicked() {
            clicked = Some(Click::Show(None));
        }
        let titles = self.files.iter().map(|tab| self.title(&tab.file));
        let titles: Vec<_> = titles.collect();
        let widths = titles.iter().map(|title| width(ui, title, true));
        let fit = widths.sum::<f32>() <= ui.available_width();
        // With a mouse wheel that only goes up and down.
        ui.style_mut().always_scroll_the_only_direction = true;
        let space = ui.available_width() - if fit { 0.0 } else { LIST };
        let row = ScrollArea::horizontal()
            .id_salt("tabs")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .max_width(space)
            .auto_shrink([false; 2]);
        row.show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, (open, title)) in self.files.iter().zip(&titles).enumerate() {
                    let is_shown = self.shown == Some(i);
                    let is_unsaved = unsaved.contains(&open.file);
                    let hint = match is_unsaved {
                        true => format!("{}\nNot saved yet (Ctrl+S)", open.file),
                        false => open.file.clone(),
                    };
                    let (name, cross) = tab(ui, title, &hint, is_shown, Some(is_unsaved));
                    if is_shown && self.is_new {
                        name.scroll_to_me(None);
                    }
                    if name.clicked() {
                        clicked = Some(Click::Show(Some(i)));
                    }
                    let is_closed = cross.is_some_and(|cross| cross.clicked());
                    if is_closed || name.clicked_by(PointerButton::Middle) {
                        clicked = Some(Click::Close(i));
                    }
                }
            });
        });
        if !fit {
            clicked = self.list(ui, &titles).or(clicked);
        }
        clicked
    }

    /// The button for a menu with all files.
    fn list(&self, ui: &mut egui::Ui, titles: &[String]) -> Option<Click> {
        let icon = RichText::new(Icon::ChevronDown.letter()).font(Icon::font(14.0));
        let button = egui::Button::new(icon).frame(false);
        let button = ui.add_sized([LIST, HEIGHT], button);
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Open files"));
        let button = button.on_hover_text("Lists all files that are open");
        let mut clicked = None;
        Popup::menu(&button).show(|ui| {
            ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                for (i, (tab, title)) in self.files.iter().zip(titles).enumerate() {
                    let line = ui.selectable_label(self.shown == Some(i), title);
                    if line.on_hover_text(&tab.file).clicked() {
                        clicked = Some(Click::Show(Some(i)));
                    }
                }
            });
        });
        clicked
    }
}

fn galley(ui: &egui::Ui, title: &str) -> Arc<egui::Galley> {
    let font = TextStyle::Button.resolve(ui.style());
    WidgetText::from(title).into_galley(ui, Some(TextWrapMode::Truncate), LONGEST, font)
}

fn width(ui: &egui::Ui, title: &str, has_cross: bool) -> f32 {
    let cross = if has_cross { CROSS + 6.0 } else { 0.0 };
    galley(ui, title).size().x + 2.0 * MARGIN + cross
}

/// One that can be closed says whether something is not saved, with a dot in place of the
/// cross. Returns what reacts to clicks: all of it, and the cross.
fn tab(
    ui: &mut egui::Ui,
    title: &str,
    hint: &str,
    is_shown: bool,
    is_unsaved: Option<bool>,
) -> (Response, Option<Response>) {
    let size = vec2(width(ui, title, is_unsaved.is_some()), HEIGHT);
    let (place, all) = ui.allocate_exact_size(size, Sense::click());
    let all = all.on_hover_text(hint);
    all.widget_info(|| WidgetInfo::selected(Role::Button, true, is_shown, title));
    let visuals = ui.visuals();
    let (fill, color) = match (is_shown, all.hovered()) {
        (true, _) => (visuals.panel_fill, visuals.widgets.active.text_color()),
        (_, true) => (
            visuals.widgets.hovered.weak_bg_fill.gamma_multiply(0.5),
            visuals.widgets.hovered.text_color(),
        ),
        _ => (
            Color32::TRANSPARENT,
            visuals.widgets.noninteractive.text_color(),
        ),
    };
    let painter = ui.painter();
    painter.rect_filled(place, 0.0, fill);
    if is_shown {
        // As that of a panel: open to the place below, which belongs to it.
        let line = Stroke::new(1.0, visuals.widgets.active.bg_fill);
        painter.rect_stroke(place, 0.0, line, egui::StrokeKind::Inside);
        let below = Stroke::new(1.0, visuals.panel_fill);
        painter.hline(place.x_range().shrink(1.0), place.bottom() - 0.5, below);
    }
    if all.has_focus() {
        let line = visuals.selection.stroke;
        painter.rect_stroke(place.shrink(1.0), 2.0, line, egui::StrokeKind::Inside);
    }
    let text = galley(ui, title);
    let at = pos2(
        place.left() + MARGIN,
        place.center().y - text.size().y / 2.0,
    );
    painter.galley(at, text, color);
    let Some(is_unsaved) = is_unsaved else {
        return (all, None);
    };

    let middle = pos2(place.right() - MARGIN - CROSS / 2.0, place.center().y);
    let square = Rect::from_center_size(middle, vec2(CROSS + 4.0, CROSS + 4.0));
    let cross = ui.interact(square, all.id.with("cross"), Sense::click());
    let cross = cross.on_hover_text("Closes this file\nCtrl+W");
    cross.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Close {title}")));
    let (painter, visuals) = (ui.painter(), ui.visuals());
    if cross.hovered() || cross.has_focus() {
        painter.rect_filled(square, 2.0, visuals.widgets.hovered.bg_fill);
    }
    let is_near = all.hovered() || cross.hovered() || cross.has_focus();
    if is_unsaved && !is_near {
        painter.circle_filled(middle, 4.0, visuals.warn_fg_color);
    } else if is_near || is_shown {
        let font: FontId = Icon::font(CROSS);
        let letter = Icon::Close.letter();
        painter.text(middle, egui::Align2::CENTER_CENTER, letter, font, color);
    }
    (all, Some(cross))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(files: &[&str]) -> Tabs {
        let mut tabs = Tabs::default();
        files.iter().for_each(|file| tabs.open(file, 0));
        tabs
    }

    #[test]
    fn a_title_has_only_the_folders_that_it_needs() {
        let all = ["scripts/rack.lang", "items/rack.lang", "a/items/rack.lang"];
        let tabs = tabs(&[&all[..], &["settings.toml", "scripts/door.lang"]].concat());
        let titles: Vec<_> = tabs.files.iter().map(|tab| tabs.title(&tab.file)).collect();
        let short = ["settings.toml", "door.lang"];
        assert_eq!(titles, [&all[..], &short].concat());
    }

    #[test]
    fn another_tab_comes_to_the_front_when_one_closes() {
        let mut tabs = tabs(&["a", "b", "c"]);
        let shown = |tabs: &Tabs| tabs.shown().map(|(file, _)| file.to_owned());
        tabs.close("a");
        assert_eq!(shown(&tabs).unwrap(), "c");
        tabs.open("b", 0);
        tabs.close("b");
        assert_eq!(shown(&tabs).unwrap(), "c");
        tabs.rename("c", "d");
        assert_eq!(shown(&tabs).unwrap(), "d");
        tabs.close("d");
        assert_eq!(shown(&tabs), None);
    }

    #[test]
    fn a_new_name_replaces_the_tab_of_a_file_that_was_deleted() {
        let mut tabs = tabs(&["a", "b", "c"]);
        tabs.open("b", 0);
        tabs.rename("b", "a");
        assert_eq!(tabs.names(), ["a", "c"]);
        assert_eq!(tabs.shown().unwrap().0, "a");
    }
}
