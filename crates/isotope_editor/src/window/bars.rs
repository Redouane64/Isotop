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
        Panel::top("actions").show(ui, |ui| {
            ui.horizontal(|ui| {
                self.actions(ui, asks);
                ui.separator();
                docking.menu(ui, &mut self.marks);
                self.menu_of_modules(ui, &added.menu, asks);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.checkbox(&mut docking.has_2d_views, "2D views");
                    self.projects(ui, asks);
                    self.play_button(ui, asks);
                    self.play_menu.show(ui);
                });
            });
        });
        if !added.tools.0.is_empty() {
            Panel::top("tools").show(ui, |ui| self.tool_bar(ui, added, asks));
        }
        Panel::bottom("state").show(ui, |ui| self.state(ui, asks));
    }

    fn play_button(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let button = ui.add_enabled(!self.is_playing, egui::Button::new("Play"));
        let hint = "Starts the game where the camera is, or else at a player start (F5)";
        if button.on_hover_text(hint).clicked() {
            asks.push(Ask::Play);
        }
    }

    fn menu_of_modules(&self, ui: &mut egui::Ui, menu: &MenuEntries, asks: &mut Vec<Ask>) {
        if menu.0.is_empty() {
            return;
        }
        ui.menu_button("Modules", |ui| {
            for entry in &menu.0 {
                if ui.button(&entry.name).clicked() {
                    asks.push(Ask::RunWith((entry.request)(&self.open())));
                }
            }
        });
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

    fn projects(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        // Otherwise it would close when people click where they want to write.
        let stays = PopupCloseBehavior::CloseOnClickOutside;
        let menu = MenuButton::new("Project").config(MenuConfig::new().close_behavior(stays));
        let (button, _) = menu.ui(ui, |ui| {
            if let Some(ask) = self.choose_project(ui) {
                asks.push(ask);
                ui.close();
            }
        });
        if button.clicked() {
            asks.push(Ask::ListProjects);
        }
    }

    fn actions(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let (undo, redo) = self.steps;
        let mut button = |text: &str, enabled: bool, hint: &str, ask: Ask| {
            let button = ui.add_enabled(enabled, egui::Button::new(text));
            if button.on_hover_text(hint).clicked() {
                asks.push(ask);
            }
        };
        let hint = "Takes back the last change that was made with a command, also by an agent \
                    (Ctrl+Z)";
        button("Undo", undo > 0, hint, Ask::Run(UNDO));
        button("Redo", redo > 0, "Ctrl+Y or Ctrl+Shift+Z", Ask::Run(REDO));
        let bounds = self.changed.unwrap_or_default();
        button(
            "Look at the change",
            self.changed.is_some(),
            "Moves the camera to what the last change added or replaced",
            Ask::LookAt(bounds),
        );
        ui.separator();
        let mut can_connect = self.agents != NO_AGENTS;
        let label = "Let agents connect";
        if ui.checkbox(&mut can_connect, label).changed() {
            asks.push(Ask::LetAgentsConnect(can_connect));
        }
        ui.weak(self.agents);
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
