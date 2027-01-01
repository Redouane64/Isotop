// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens the scripts behind what is in the map, in tabs beside the 3D view.

use super::*;
use project::split_package;
use ui_egui::Icon;
use ui_egui::egui::{Button, Role, WidgetInfo};
use world::EntityType;

const ICON: f32 = 14.0;

/// The row with the script of a type. A click puts the file into `opens`.
pub(super) fn open_script(
    ui: &mut egui::Ui,
    known: Option<&EntityType>,
    opens: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        ui.weak("Script");
        let Some(script) = known.and_then(EntityType::script) else {
            let (text, why) = match known {
                Some(known) => (
                    "built into the program",
                    format!(
                        "The type {} is part of the program, so it has no script",
                        known.name()
                    ),
                ),
                None => ("none", "No script defines this type".into()),
            };
            ui.weak(text).on_hover_text(why);
            return;
        };
        let (package, file) = split_package(script);
        let name = file.rsplit('/').next().unwrap_or(file);
        let icon = RichText::new(Icon::Script.letter()).font(Icon::font(ICON));
        let mut hint = format!("{file}\nOpens it in a tab beside the 3D view");
        if let Some(package) = package {
            hint += &format!(". It is from the package {package}.");
        }
        let button = ui.add(Button::new((icon, name)).truncate());
        let button = button.on_hover_text(hint);
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Open {name}")));
        if button.clicked() {
            *opens = Some(file.into());
        }
    });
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
