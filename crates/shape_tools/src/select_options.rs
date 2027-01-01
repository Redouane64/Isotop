// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What people can choose for the tool Select, in the ribbon.

use crate::Shared;
use crate::aim::brushes;
use crate::hold::owners as owner_lines;
use crate::line::ShapeLine;
use crate::owner::{Owner, owners};
use crate::ride::{made_on_path, path_property, put_on_path, rider};
use crate::split::hollowed;
use crate::volume::{force, is_volume, ladder, water};
use editor_api::egui::{Button, DragValue, ScrollArea, TextEdit, Ui};
use editor_api::{Icon, Open, Request, RibbonButton};
use serde_json::json;
use std::collections::BTreeMap;

/// Returns the new angle once the mouse lets go of it, or it was written.
pub fn choose_angle(ui: &mut Ui, dragged: &mut Option<f64>, old: f64) -> Option<f64> {
    let mut angle = dragged.unwrap_or(old);
    let field = DragValue::new(&mut angle)
        .range(-360.0..=360.0)
        .clamp_existing_to_range(false)
        // As many as `line::number` writes.
        .max_decimals(6)
        .update_while_editing(false)
        .prefix("Turned to ")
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
            ui.add_enabled(false, RibbonButton::new(Icon::Puzzle, "Make entity"))
                .on_hover_text(MAKE_ENTITY)
                .on_disabled_hover_text(
                    "Water and ladders can't belong to an entity, because they never move. For a \
                     force, write the name of one at entity in the panel Properties",
                );
        }
        return;
    }
    RibbonButton::new(Icon::Puzzle, "Make entity").list(ui, MAKE_ENTITY, |ui| {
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
}

const PUT_ON_PATH: &str = "Puts a train on a path, turned along it, or a stop at the nearest \
                           place. Shapes that belong to nothing become a train.";

/// The menu that puts what is selected on a path. Returns why it can't.
pub fn choose_path(
    ui: &mut Ui,
    shared: &mut Shared,
    open: &Open,
    found: &BTreeMap<usize, &str>,
    requests: &mut Vec<Request>,
) -> Option<String> {
    let map = open.map?;
    let follows = |line: &usize| {
        let mut entities = map.entities.iter();
        let entity = entities.find(|entity| entity.line == Some(*line));
        let known = entity.and_then(|entity| open.entity_types.get(&entity.type_name));
        known.and_then(path_property).is_some()
    };
    let owners = owner_lines(map);
    let is_rider = |line: &usize| follows(line) || owners.get(line).is_some_and(follows);
    let models = map.models.iter().map(|model| model.line);
    let shapes = brushes(map).map(|brush| brush.line).chain(models).flatten();
    let shapes =
        shapes.filter(|line| !owners.contains_key(line) && map.followed_by(*line).is_none());
    let shapes = shapes.filter_map(|line| Some((line, *found.get(&line)?)));
    let shapes: BTreeMap<usize, &str> = shapes.collect();
    let is_any = found.keys().any(is_rider);
    if !is_any && (shapes.len() != found.len() || rider(open.entity_types).is_none()) {
        return None;
    }
    let button = RibbonButton::new(Icon::Path, "Put on path");
    if map.paths.is_empty() {
        let hint = "The map has no path yet. Draw one with the tool Path.";
        ui.add_enabled(false, button)
            .on_hover_text(PUT_ON_PATH)
            .on_disabled_hover_text(hint);
        return None;
    }
    let mut refused = None;
    button.list(ui, PUT_ON_PATH, |ui| {
        let list = ScrollArea::vertical().max_height(300.0);
        list.show(ui, |ui| {
            for named in &map.paths {
                let button = ui.button(&named.name);
                let hint = "Puts it at the nearest place on this path";
                if !button.on_hover_text(hint).clicked() {
                    continue;
                }
                ui.close();
                let lines = found.keys().copied().collect();
                let at = (map, open.text);
                let request = match is_any {
                    true => put_on_path(&lines, at, &named.name, None, open.entity_types)
                        .map(|new| shared.write(open, new)),
                    false => made_on_path(&shapes, at, &named.name, open.entity_types)
                        .map(|new| shared.write_made(open, &shapes, new)),
                };
                match request {
                    Ok(request) => requests.push(request),
                    Err(why) => refused = Some(why),
                }
            }
        });
    });
    refused
}

pub fn hollow(
    ui: &mut Ui,
    shared: &mut Shared,
    open: &Open,
    (line, shape): (usize, &ShapeLine),
    requests: &mut Vec<Request>,
) {
    let room = hollowed(shape, shared.grid);
    let button = RibbonButton::new(Icon::Hollow, "Hollow");
    let button = ui.add_enabled(room.is_ok(), button);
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
        (
            "Make force",
            force(shape),
            "Makes the box a place that moves whatever is in it. It starts as a conveyor towards \
             +X. The panel Properties makes wind, a jump pad or other gravity of it. Nobody sees it.",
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
