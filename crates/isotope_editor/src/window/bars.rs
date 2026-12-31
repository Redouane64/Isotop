// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The bars at the top and at the bottom of the window.

use super::*;

impl Shown {
    /// The bars at the top and at the bottom, which always stay there.
    pub(super) fn bars(
        &mut self,
        ui: &mut egui::Ui,
        asks: &mut Vec<Ask>,
        docking: &mut Docking,
        added: &mut Added,
    ) {
        Panel::top("menus").show(ui, |ui| {
            self.menu_bar(ui, asks, docking, &added.menu);
        });
        if !added.tools.0.is_empty() {
            Panel::top("tools").show(ui, |ui| self.tool_bar(ui, added, asks));
        }
        Panel::bottom("state").show(ui, |ui| self.state(ui, asks));
    }

    /// The tools, and what people can choose for the one in use.
    fn tool_bar(&self, ui: &mut egui::Ui, added: &mut Added, asks: &mut Vec<Ask>) {
        ui.horizontal(|ui| {
            ui.weak("Tools");
            for (i, tool) in added.tools.0.iter().enumerate() {
                let is_chosen = added.chosen == Some(i);
                if ui.selectable_label(is_chosen, tool.name()).clicked() {
                    added.chosen = (!is_chosen).then_some(i);
                }
            }
            if let Some(i) = added.chosen {
                ui.separator();
                let mut requests = Vec::new();
                added.tools.0[i].options(ui, &self.open(), &mut requests);
                asks.extend(requests.into_iter().map(Ask::RunWith));
            }
        });
    }

    pub(super) fn errors(&self, ui: &mut egui::Ui) {
        for text in [&self.refused, &self.broken].into_iter().flatten() {
            ui.colored_label(ui.visuals().error_fg_color, text);
        }
    }

    pub(super) fn doing(&self) -> String {
        let doing = self.preparing.unwrap_or("Ready");
        match self.percent {
            Some(percent) => format!("{doing}: {percent}%"),
            None => doing.into(),
        }
    }

    fn state(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        self.errors(ui);
        if let Some((command, result)) = &self.result {
            ui.collapsing(format!("Result of {command}"), |ui| {
                let text = ScrollArea::vertical().max_height(120.0);
                text.show(ui, |ui| ui.label(result));
            });
        }
        if !self.warnings.is_empty() {
            let title = format!("Warnings: {}", self.warnings.len());
            ui.collapsing(title, |ui| {
                let list = ScrollArea::vertical().max_height(120.0);
                list.show(ui, |ui| {
                    for warning in &self.warnings {
                        let Some(place) = warning.place else {
                            ui.label(&warning.text);
                            continue;
                        };
                        if ui.selectable_label(false, &warning.text).clicked() {
                            asks.push(Ask::LookAt(place));
                        }
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            ui.label(self.doing());
            // As high as the text, so that nothing moves.
            if self.percent.is_some() && ui.small_button("Stop").clicked() {
                asks.push(Ask::StopLight);
            }
            if self.is_playing {
                ui.strong("The game is running");
            }
            ui.weak(
                "Hold the right mouse button to look around, and fly with W A S D, E up, Q down. \
                 Shift is faster.",
            );
        });
    }
}
