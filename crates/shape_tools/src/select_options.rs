// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What people can choose for the tool Select, in the row below the tool bar.

use crate::Shared;
use crate::aim::brushes;
use crate::line::ShapeLine;
use crate::owner::{Owner, owners};
use crate::split::hollowed;
use crate::volume::{is_volume, ladder, water};
use editor_api::egui::containers::menu::{MenuButton, MenuConfig};
use editor_api::egui::{
    Button, DragValue, PopupCloseBehavior, Response, RichText, Role, ScrollArea, TextEdit, Ui,
    WidgetInfo,
};
use editor_api::{Icon, Open, Request};
use serde_json::json;
use std::collections::BTreeMap;

/// A small button with only an icon. Its name is for screen readers.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str, hint: &str, is_on: bool) -> Response {
    let icon = RichText::new(icon.letter()).font(Icon::font(16.0));
    let button = ui.add(Button::selectable(is_on, icon));
    button.widget_info(|| WidgetInfo::selected(Role::Button, true, is_on, name));
    button.on_hover_text(hint)
}

/// Returns the new angle once the mouse lets go of it, or it was written.
pub fn choose_angle(ui: &mut Ui, dragged: &mut Option<f64>, old: f64) -> Option<f64> {
    let mut angle = dragged.unwrap_or(old);
    let field = DragValue::new(&mut angle)
        .range(-360.0..=360.0)
        .clamp_existing_to_range(false)
        // As many as `line::number` writes.
        .max_decimals(6)
        .update_while_editing(false)
        .prefix("Angle ")
        .suffix("°");
    let hint = "How far it is turned to the left, seen from above. 0 is towards +X. Drag it, or \
                click it to write.";
    if ui.add(field).on_hover_text(hint).dragged() {
        *dragged = Some(angle);
        return None;
    }
    *dragged = None;
    // The field rounds an angle that someone only clicked.
    ((angle - old).abs() > 2e-6).then_some(angle)
}

const MAKE_ENTITY: &str = "Makes a door, a button or something else of the selected shapes";

/// The menu that makes an entity of the shapes and models among what is selected.
pub fn choose_owner(
    ui: &mut Ui,
    shared: &mut Shared,
    open: &Open,
    found: &BTreeMap<usize, &str>,
    requests: &mut Vec<Request>,
) {
    let Some(map) = open.map else {
        return;
    };
    let models = map.models.iter().map(|model| model.line);
    let shapes = brushes(map).map(|brush| brush.line).chain(models).flatten();
    let shapes = shapes.filter_map(|line| Some((line, *found.get(&line)?)));
    let shapes: BTreeMap<usize, &str> = shapes.collect();
    if shapes.is_empty() {
        let mut others = found.values().filter_map(|text| ShapeLine::new(text));
        if others.any(|other| is_volume(&other)) {
            ui.add_enabled(false, Button::new("Make entity"))
                .on_hover_text(MAKE_ENTITY)
                .on_disabled_hover_text(
                    "Water and ladders can't belong to an entity, because they never move",
                );
        }
        return;
    }
    let menu = ui.menu_button("Make entity", |ui| {
        let owners = owners(map, &shapes);
        let mut chosen = None;
        for name in owners.iter().flatten().filter(|_| owners.len() > 1) {
            let button = ui.button(format!("Add to {name}"));
            let hint = "Makes all selected shapes a part of this entity";
            if button.on_hover_text(hint).clicked() {
                chosen = Some(Owner::Old(name));
            }
        }
        if owners.iter().any(Option::is_some) {
            let button = ui.button("Back to the world");
            let hint = "Takes the selected shapes out of their entity";
            if button.on_hover_text(hint).clicked() {
                chosen = Some(Owner::World);
            }
            ui.separator();
        }
        let list = ScrollArea::vertical().max_height(300.0);
        list.show(ui, |ui| {
            let types = open.entity_types.iter().filter(|t| t.does_need_shapes());
            for entity_type in types {
                let button = ui.button(entity_type.name());
                if button.on_hover_text(entity_type.description()).clicked() {
                    chosen = Some(Owner::New(entity_type));
                }
            }
        });
        if let Some(to) = chosen {
            requests.extend(shared.give(open, &shapes, &to));
            ui.close();
        }
    });
    menu.response.on_hover_text(MAKE_ENTITY);
}

/// The buttons that turn a single shape.
pub fn turn(
    ui: &mut Ui,
    shared: &mut Shared,
    open: &Open,
    (line, shape): (usize, &ShapeLine),
    requests: &mut Vec<Request>,
) {
    for (name, to_left) in [("Turn left", true), ("Turn right", false)] {
        let button = ui.button(name);
        let button = button.on_hover_text("By 90 degrees, seen from above");
        if button.clicked()
            && let Some(new) = shape.turned(to_left, shared.grid)
        {
            requests.push(shared.replace(open, line, &[new]));
        }
    }
}

pub fn hollow(
    ui: &mut Ui,
    shared: &mut Shared,
    open: &Open,
    (line, shape): (usize, &ShapeLine),
    requests: &mut Vec<Request>,
) {
    let room = hollowed(shape, shared.grid);
    let button = ui.add_enabled(room.is_ok(), Button::new("Hollow"));
    let button = button.on_hover_text("Makes a room, with walls as thick as the grid");
    match room {
        Ok(room) if button.clicked() => requests.push(shared.replace(open, line, &room)),
        Ok(_) => {}
        Err(why) => drop(button.on_disabled_hover_text(why)),
    }
}

/// The buttons that make something else of a single box, which is no shape any more.
pub fn make_volume(
    ui: &mut Ui,
    shared: &mut Shared,
    open: &Open,
    (line, shape): (usize, &ShapeLine),
    requests: &mut Vec<Request>,
) {
    for (name, new, hint) in [
        (
            "Make water",
            water(shape),
            "Fills the place of the box with water that has the same texture",
        ),
        (
            "Make ladder",
            ladder(shape),
            "Makes the box a place where players climb, along its thinnest side. Nobody sees it, \
             so build its rungs from boxes.",
        ),
    ] {
        let button = ui.add_enabled(new.is_ok(), Button::new(name));
        let button = button.on_hover_text(hint);
        match new {
            Ok(new) if button.clicked() => {
                requests.push(shared.replace(open, line, &[new]));
                ui.close();
            }
            Ok(_) => {}
            Err(why) => drop(button.on_disabled_hover_text(why)),
        }
    }
}

/// A menu for what people need less often, so that the rest fits into a narrow window.
pub fn more(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    // Otherwise a click into its field would close it.
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let (button, _) = MenuButton::new("More actions").config(config).ui(ui, add);
    button.on_hover_text("Makes water, a ladder or a group of what is selected");
}

/// `name` is what people wrote so far.
pub fn save_group(
    ui: &mut Ui,
    name: &mut String,
    open: &Open,
    lines: &[usize],
    requests: &mut Vec<Request>,
) {
    let field = TextEdit::singleline(name)
        .hint_text("Name of a group")
        .desired_width(120.0);
    let field = ui.add(field);
    field.on_hover_text("A name for what is selected, to save it as a group");
    let button = ui.add_enabled(!name.is_empty(), Button::new("Save group"));
    let hint = "Saves what is selected under this name. The tool Place can then add it to any \
                map of the project.";
    let button = button.on_disabled_hover_text("Write a name for the group first");
    if button.on_hover_text(hint).clicked() {
        requests.push(Request {
            command: "save-group".into(),
            input: json!({
                "folder": open.folder,
                "map": open.map_name,
                "revision": open.revision,
                "lines": lines,
                "group": format!("groups/{name}.group"),
            }),
        });
        ui.close();
    }
}
