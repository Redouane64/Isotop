// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The texts of the project that are open, each in a tab beside the 3D view.

use super::*;
use ui_egui::Icon;
use ui_egui::egui::Button;

const MAP: &str = "3D view";
const ICON: f32 = 12.0;

#[derive(Default)]
pub struct Tabs {
    files: Vec<Tab>,
    /// The one in front of the 3D view.
    shown: Option<usize>,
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
    pub fn open(&mut self, file: &str, editor: usize) {
        let mut files = self.files.iter();
        let place = files.position(|tab| tab.file == file);
        self.shown = Some(place.unwrap_or_else(|| {
            let file = file.into();
            self.files.push(Tab { file, editor });
            self.files.len() - 1
        }));
    }

    /// The file in front of the 3D view, and what shows it.
    pub fn shown(&self) -> Option<(&str, usize)> {
        let tab = &self.files[self.shown?];
        Some((&tab.file, tab.editor))
    }

    pub fn show_map(&mut self) {
        self.shown = None;
    }

    fn close(&mut self, i: usize) {
        self.files.remove(i);
        self.shown = match self.shown {
            Some(shown) if shown > i => Some(shown - 1),
            Some(shown) if shown == i => i.checked_sub(1),
            shown => shown,
        };
    }

    /// Nothing if no file is open.
    pub fn bar(&mut self, ui: &mut egui::Ui, unsaved: &[String]) {
        if self.files.is_empty() {
            return;
        }
        let mut clicked = None;
        let bar = Panel::top("files").show_separator_line(false);
        bar.show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let map = ui.selectable_label(self.shown.is_none(), MAP);
                if map.on_hover_text("Shows the map again").clicked() {
                    clicked = Some(Click::Show(None));
                }
                for (i, tab) in self.files.iter().enumerate() {
                    let name = tab.file.rsplit('/').next().unwrap_or_default();
                    let is_unsaved = unsaved.contains(&tab.file);
                    let dot = if is_unsaved { " \u{25cf}" } else { "" };
                    let label = ui.selectable_label(self.shown == Some(i), format!("{name}{dot}"));
                    if label.on_hover_text(&tab.file).clicked() {
                        clicked = Some(Click::Show(Some(i)));
                    }
                    let close = RichText::new(Icon::Close.letter()).font(Icon::font(ICON));
                    let close = ui.add(Button::new(close).frame(false));
                    if close.on_hover_text("Closes this file").clicked() {
                        clicked = Some(Click::Close(i));
                    }
                }
            });
        });
        match clicked {
            Some(Click::Show(tab)) => self.shown = tab,
            Some(Click::Close(tab)) => self.close(tab),
            None => return,
        }
        ui.ctx().request_repaint();
    }
}
