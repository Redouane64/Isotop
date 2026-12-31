// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens the scripts behind what is in the map, in whichever panel shows files.

use super::*;
use project::split_package;
use ui_egui::egui::Button;
use world::EntityType;

/// The button for the script of a type, which is gray if there is none. A click puts the
/// file into `opens`.
pub(super) fn open_script(
    ui: &mut egui::Ui,
    known: Option<&EntityType>,
    opens: &mut Option<String>,
) {
    let script = known.and_then(EntityType::script);
    let why = match known {
        Some(known) => format!(
            "The type {} is built into the program, so it has no script",
            known.name()
        ),
        None => "No script defines this type".into(),
    };
    let button = ui.add_enabled(script.is_some(), Button::new("Open script"));
    let button = button
        .on_hover_text("Shows the script that defines this type, in the panel Files")
        .on_disabled_hover_text(why);
    if let Some(script) = script.filter(|_| button.clicked()) {
        let (_, file) = split_package(script);
        *opens = Some(file.into());
    }
}

impl Editor {
    pub(super) fn open_file(&mut self, file: &str) {
        let open = self.shown.open();
        let mut panels = self.added.panels.0.iter_mut();
        match panels.position(|panel| panel.open_file(file, &open)) {
            Some(panel) => self.docking.open(Pane::Added(panel)),
            None => self.shown.refused = Some(format!("No panel can show {file}")),
        }
    }
}
