// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens the scripts behind what is in the map, in tabs beside the 3D view.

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
        .on_hover_text("Shows the script that defines this type, in a tab beside the 3D view")
        .on_disabled_hover_text(why);
    if let Some(script) = script.filter(|_| button.clicked()) {
        let (_, file) = split_package(script);
        *opens = Some(file.into());
    }
}

impl Editor {
    pub(super) fn open_file(&mut self, file: &str) {
        let mut editors = self.added.editors.0.iter();
        match editors.position(|editor| editor.can_show(file)) {
            Some(editor) => self.shown.tabs.open(file, editor),
            None => self.shown.refused = Some(format!("Nothing here can show {file}")),
        }
    }
}
