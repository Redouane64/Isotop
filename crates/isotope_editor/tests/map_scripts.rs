// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens the script of an entity, and lists the scripts of the map, in the panel "Files".

mod editor;

use editor::*;
use isotope_editor::window::Editor;
use platform_api::Event;
use std::fs;

const PILLAR: &str = "entity_type('pillar', 'Sinks')\n";
const BELL: &str = "entity_type('bell', 'Rings')\n";
const SECTION: &str = "Scripts of this map";
const VIEWS: &str = "View scripts on this map";

fn write_file(project: &Project, file: &str, text: &str) {
    let path = project.workspace.join("game").join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A map with a door and with a pillar called `left`, and another script that it doesn't use.
fn project(test: &str) -> Project {
    let mut project = Project::new(test);
    write_file(&project, "scripts/pillar.luau", PILLAR);
    write_file(&project, "scripts/bell.luau", BELL);
    project.add("entity pillar  name left");
    project
}

fn has(editor: &Editor, text: &str) -> bool {
    editor.place_of(text).is_ok()
}

fn keep_picture(editor: &mut Editor, name: &str) {
    if let Ok(folder) = std::env::var("PICTURES") {
        save(&picture(editor), &format!("{folder}/{name}.png"));
    }
}

fn point(at: u32, [x, y]: [f32; 2]) -> (u32, Event) {
    (at, Event::PointerMoved { x, y })
}

#[test]
fn a_script_opens_from_an_entity_and_keeps_what_is_not_saved() {
    let mut project = project("open-script");
    let mut events = left(5, on("pillar left"));
    events.extend(left(12, on("Open script")));
    // Not saved.
    events.extend(write(30, on(PILLAR), "mine"));
    events.extend(left(40, on("bell.luau")));
    // Another tab in front of it, or none.
    events.extend(menu(50, "View", "Files"));
    events.extend(left(65, on("Open script")));
    events.extend(left(85, on("door hall")));
    events.push(point(95, on("Open script")));
    project.open(120, events, |_, frame, editor| match frame {
        10 => assert!(!has(editor, SECTION)),
        29 => {
            assert!(has(editor, PILLAR) && has(editor, SECTION));
            keep_picture(editor, "opened");
        }
        49 => assert!(has(editor, BELL) && has(editor, "pillar.luau (not saved)")),
        64 => assert!(!has(editor, SECTION)),
        84 => {
            assert!(has(editor, "mine") && has(editor, "pillar.luau (not saved)"));
            keep_picture(editor, "again");
        }
        119 => {
            let why = "The type door is built into the program, so it has no script";
            assert!(has(editor, why));
            keep_picture(editor, "door");
        }
        _ => {}
    });
    let script = project.workspace.join("game/scripts/pillar.luau");
    assert_eq!(fs::read_to_string(script).unwrap(), PILLAR);
}

#[test]
fn the_text_comes_into_view_below_long_lists() {
    let mut project = project("open-long");
    for i in 0..20 {
        let script = format!("entity_type('thing{i}', '')\n");
        write_file(&project, &format!("scripts/thing{i}.luau"), &script);
    }
    let long = "-- A long script\n".repeat(60);
    write_file(
        &project,
        "scripts/pillar.luau",
        &(PILLAR.to_owned() + &long),
    );
    let map = project.map() + &"entity pillar\n".repeat(60);
    project.write_map(&map);
    let mut events = left(5, on("pillar left"));
    events.extend(left(12, on("Open script")));
    project.open(40, events, |_, frame, editor| {
        if frame == 39 {
            keep_picture(editor, "long");
            let [_, y] = editor.place_of("Save").unwrap();
            // Without that, only its first lines were above the bottom.
            assert!(y < 400.0, "{y}");
        }
    });
}

#[test]
fn the_script_of_a_built_in_type_does_not_open() {
    let mut project = project("open-door");
    let mut events = left(5, on("door hall"));
    events.extend(left(12, on("Open script")));
    project.open(30, events, |_, frame, editor| {
        if frame == 29 {
            assert!(!has(editor, SECTION));
        }
    });
}

#[test]
fn the_list_has_what_the_map_uses_and_follows_changes() {
    let mut project = project("map-scripts");
    write_file(&project, "view-scripts/speed.luau", "function draw() end\n");
    write_file(&project, "view-scripts/other.luau", "function draw() end\n");
    let folder = project.workspace.join("game");
    let settings = fs::read_to_string(folder.join("isotope.toml")).unwrap();
    let choose = |name: &str| {
        let chosen = format!("\n[maps.\"maps/test.map\"]\nview_scripts = [\"{name}\"]\n");
        fs::write(folder.join("isotope.toml"), settings.clone() + &chosen).unwrap();
    };
    choose("speed");
    let old = "scripts/pillar.luau";
    let (new, bell) = ("scripts/column.luau", "scripts/bell.luau");
    let (speed, other) = ("view-scripts/speed.luau", "view-scripts/other.luau");
    let mut events = menu(5, "View", "Files");
    events.extend(left(22, on("left")));
    events.extend(left(130, on("maps/start.map")));
    let is_shown = |editor: &Editor, shown: &[&str]| {
        for file in [old, new, bell, speed, other] {
            assert_eq!(has(editor, file), shown.contains(&file), "{file}");
        }
    };
    project.open(150, events, |project, frame, editor| match frame {
        20 => {
            is_shown(editor, &[old, speed]);
            assert!(has(editor, VIEWS) && !has(editor, "Open script"));
        }
        30 => {
            // The entity is selected, as the heading of Properties says.
            assert!(has(editor, "Open script"));
            keep_picture(editor, "list");
            fs::rename(folder.join(old), folder.join(new)).unwrap();
        }
        50 => {
            is_shown(editor, &[new, speed]);
            choose("other");
        }
        70 => {
            is_shown(editor, &[new, other]);
            fs::write(folder.join(new), "entity_type('column', 'Sinks')").unwrap();
        }
        90 => {
            is_shown(editor, &[other]);
            project.add("entity bell");
        }
        110 => {
            is_shown(editor, &[bell, other]);
            assert!(has(editor, "unnamed, line 10"));
        }
        // This map chooses nothing, so it has every view script.
        149 => is_shown(editor, &[speed, other]),
        _ => {}
    });
}
