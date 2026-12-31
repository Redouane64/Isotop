// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panels that modules add, on the right side of the window.

use editor_api::{Open, Panel, Panels, Request};
use ui_egui::egui::{self, ScrollArea};

pub struct Added(Vec<Entry>);

struct Entry {
    panel: Box<dyn Panel>,
    is_open: bool,
}

impl Added {
    pub fn new(panels: Panels) -> Self {
        let panels = panels.0.into_iter();
        let closed = |panel| Entry {
            panel,
            is_open: false,
        };
        Self(panels.map(closed).collect())
    }

    /// Opens and closes them.
    pub fn menu(&mut self, ui: &mut egui::Ui) {
        if self.0.is_empty() {
            return;
        }
        ui.separator();
        ui.menu_button("Panels", |ui| {
            for Entry { panel, is_open } in &mut self.0 {
                ui.checkbox(is_open, panel.name());
            }
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, open: &Open) -> Vec<Request> {
        let mut requests = Vec::new();
        if !self.0.iter().any(|entry| entry.is_open) {
            return requests;
        }
        let side = egui::Panel::right("added").default_size(230.0);
        side.show(ui, |ui| {
            let list = ScrollArea::vertical().auto_shrink([false; 2]);
            list.show(ui, |ui| {
                for (i, Entry { panel, is_open }) in self.0.iter_mut().enumerate() {
                    if !*is_open {
                        continue;
                    }
                    ui.heading(panel.name());
                    // Two panels can use the same names inside.
                    ui.push_id(i, |ui| panel.draw(ui, open, &mut requests));
                    ui.separator();
                }
            });
        });
        requests
    }
}
