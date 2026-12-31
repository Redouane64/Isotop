// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::Texts;
use editor_api::egui::{CollapsingHeader, RichText, ScrollArea, Ui};
use editor_api::{Icon, MapScript, Open, icon_of, map_scripts};
use project::split_package;

/// Of the list.
const HEIGHT: f32 = 200.0;
/// Below each script. The panel Entities has all of them.
const MAX_ENTITIES: usize = 50;
const ICON: f32 = 14.0;

impl Texts {
    /// The scripts that the open map uses, with their entities.
    pub(crate) fn scripts(&mut self, ui: &mut Ui, open: &Open) {
        let Some(map) = open.map else {
            return;
        };
        let part = CollapsingHeader::new("Scripts of this map").default_open(true);
        let part = part.show(ui, |ui| {
            let list = ScrollArea::vertical()
                .id_salt("scripts")
                .auto_shrink([false, true]);
            list.max_height(HEIGHT).show(ui, |ui| {
                let scripts = map_scripts(open.entity_types, map);
                for script in &scripts {
                    let (package, file) = split_package(script.file);
                    self.script(ui, file, package, script.entity_type.description());
                    ui.indent(script.file, |ui| self.entities(ui, open, script));
                }
                let views = open.files.view_scripts();
                if scripts.is_empty() {
                    ui.weak("No entity of this map is from a script.");
                }
                if !views.is_empty() {
                    ui.weak("View scripts on this map");
                }
                for view in views {
                    let hint = "Runs on this map in the game of each player";
                    self.script(ui, &view.name, view.package.as_deref(), hint);
                }
            });
        });
        let hint = "Shows or hides the scripts that this map uses";
        part.header_response.on_hover_text(hint);
        ui.separator();
    }

    fn script(&mut self, ui: &mut Ui, file: &str, package: Option<&str>, what: &str) {
        let mut hint = format!("{what}\n\nClick to show the script");
        if let Some(package) = package {
            hint += &format!(". It is from the package {package}.");
        }
        let is_chosen = self.chosen.as_deref() == Some(file);
        if ui
            .selectable_label(is_chosen, file)
            .on_hover_text(hint)
            .clicked()
        {
            self.show(file);
        }
    }

    fn entities(&mut self, ui: &mut Ui, open: &Open, script: &MapScript) {
        let entities = open.map.map_or(&[][..], |map| &map.entities);
        let icon = icon_of(Some(script.entity_type)).letter();
        for &i in script.entities.iter().take(MAX_ENTITIES) {
            let entity = &entities[i];
            let mut properties = entity.properties.iter();
            let name = properties.find(|(property, _)| property == "name");
            let name = match (name, entity.line) {
                (Some((_, name)), _) => name.clone(),
                (None, Some(line)) => format!("unnamed, line {line}"),
                (None, None) => "unnamed".into(),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).font(Icon::font(ICON)));
                let row = ui.selectable_label(false, name);
                let hint = "Selects this entity and shows its properties";
                if row.on_hover_text(hint).clicked() {
                    self.entity = Some(i);
                }
            });
        }
        let count = script.entities.len();
        if count > MAX_ENTITIES {
            let more = count - MAX_ENTITIES;
            ui.weak(format!("and {more} more, in the panel Entities"));
        }
    }
}
