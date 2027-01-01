// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The row that says what of the open map uses a script.

use crate::button::{button, width_of};
use editor_api::egui::{Role, ScrollArea, Ui, WidgetInfo};
use editor_api::{Icon, Open, icon_of, map_scripts};
use map_api::Entity;
use project::split_package;

/// In the list of those that the row has no room for. The panel Entities has all of them.
const MAX_LISTED: usize = 200;
const LIST_HEIGHT: f32 = 300.0;
/// For the button that opens it.
const MORE_WIDTH: f32 = 60.0;
const HINT: &str = "Selects this entity and shows it in the map";

/// Nothing for other files, or while no map is open. Returns the entity that someone clicked,
/// as an index into `Map::entities`.
pub(crate) fn users(ui: &mut Ui, file: &str, open: &Open) -> Option<usize> {
    let map = open.map?;
    let is_view = file.starts_with("view-scripts/");
    if !is_view && !file.starts_with("scripts/") {
        return None;
    }
    let mut found = Vec::new();
    for script in map_scripts(open.entity_types, map) {
        if split_package(script.file).1 == file {
            let icon = icon_of(Some(script.entity_type));
            found.extend(script.entities.into_iter().map(|i| (i, icon)));
        }
    }
    if found.is_empty() {
        let runs = || {
            open.files
                .view_scripts()
                .iter()
                .any(|view| view.name == file)
        };
        let used = || open.files.used_by_map();
        let text = match is_view {
            true if runs() => "Runs on this map in the game of each player",
            _ if used().is_some_and(|used| used.iter().any(|other| other == file)) => {
                "Other scripts of this map use this script."
            }
            true => "Doesn't run on this map",
            false => "No entity of this map uses this script.",
        };
        ui.weak(text);
        return None;
    }
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.weak("Used by:");
        let mut rest = found.iter().map(|&(i, icon)| (i, icon, &map.entities[i]));
        let count = rest.len();
        for shown in 0..count {
            let mut next = rest.clone();
            let Some((i, icon, entity)) = next.next() else {
                break;
            };
            let name = name_of(entity);
            let needed = width_of(ui, &name);
            let more = if shown + 1 < count { MORE_WIDTH } else { 0.0 };
            if needed + more > ui.available_width() {
                break;
            }
            if entity_button(ui, icon, &name) {
                clicked = Some(i);
            }
            rest = next;
        }
        if rest.len() == 0 {
            return;
        }
        let more = ui.menu_button(format!("+{}", rest.len()), |ui| {
            let list = ScrollArea::vertical().max_height(LIST_HEIGHT);
            list.show(ui, |ui| {
                let hidden = rest.len().saturating_sub(MAX_LISTED);
                for (i, icon, entity) in rest.take(MAX_LISTED) {
                    let name = name_of(entity);
                    if entity_button(ui, icon, &name) {
                        clicked = Some(i);
                        ui.close();
                    }
                }
                if hidden > 0 {
                    ui.weak(format!("and {hidden} more, in the panel Entities"));
                }
            });
        });
        let hint = "Lists the other entities that use this script";
        more.response.on_hover_text(hint);
    });
    clicked
}

fn entity_button(ui: &mut Ui, icon: Icon, name: &str) -> bool {
    let button = button(ui, icon, name, HINT, None);
    // The name alone is also in other panels.
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Show {name}")));
    button.clicked()
}

fn name_of(entity: &Entity) -> String {
    let mut properties = entity.properties.iter();
    let name = properties.find(|(property, _)| property == "name");
    match (name, entity.line) {
        (Some((_, name)), _) => name.clone(),
        (None, Some(line)) => format!("unnamed, line {line}"),
        (None, None) => "unnamed".into(),
    }
}
