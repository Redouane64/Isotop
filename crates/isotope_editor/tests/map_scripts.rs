// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Goes from an entity to its script, and from a script to the entities that use it.

mod editor;

use editor::*;
use isotope_editor::window::Editor;
use platform_api::Event;
use std::fs;

const PILLAR: &str = "entity_type('pillar', 'Sinks')\n";
const BELL: &str = "entity_type('bell', 'Rings')\n";
const OPEN: &str = "Open pillar.luau";
const USERS: &str = "Used by:";

/// A map with a door and with a pillar called `left`, and another script that it doesn't use.
fn project(test: &str) -> Project {
    let mut project = Project::new(test);
    project.write_file("scripts/pillar.luau", PILLAR);
    project.write_file("scripts/bell.luau", BELL);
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
    events.extend(left(12, on(OPEN)));
    // Not saved.
    events.extend(write(30, on(PILLAR), "mine"));
    events.extend(left(40, on("3D view")));
    events.extend(left(50, on(OPEN)));
    events.extend(left(70, on("door hall")));
    events.push(point(80, on("built into the program")));
    project.open(100, events, |_, frame, editor| match frame {
        10 => assert!(!has(editor, USERS)),
        29 => {
            assert!(has(editor, PILLAR) && has(editor, USERS));
            keep_picture(editor, "opened");
        }
        49 => assert!(!has(editor, "mine")),
        69 => assert!(has(editor, "mine") && has(editor, "Show left")),
        99 => {
            let why = "The type door is part of the program, so it has no script";
            assert!(has(editor, why) && !has(editor, OPEN));
            keep_picture(editor, "door");
        }
        _ => {}
    });
    let script = project.workspace.join("game/scripts/pillar.luau");
    assert_eq!(fs::read_to_string(script).unwrap(), PILLAR);
}

#[test]
fn a_script_names_its_entities_and_a_click_selects_one() {
    let mut project = project("script-users");
    let mut map = project.map();
    for i in 0..250 {
        map += &format!("entity pillar  name pillar-{i}\n");
    }
    project.write_map(&map);
    let mut events = left(5, on("pillar left"));
    events.extend(left(12, on(OPEN)));
    events.extend(left(40, on("Show pillar-2")));
    events.extend(left(60, on(OPEN)));
    events.extend(left(80, on("+243")));
    events.extend(left(90, on("Show pillar-12")));
    project.open(110, events, |_, frame, editor| match frame {
        39 => {
            assert!(has(editor, "Show left") && !has(editor, "Show pillar-200"));
            keep_picture(editor, "users");
        }
        // The map is in front again, with this entity selected.
        59 => assert!(!has(editor, USERS) && has(editor, "pillar-2")),
        89 => {
            assert!(has(editor, "and 43 more, in the panel Entities"));
            keep_picture(editor, "more");
        }
        109 => assert!(!has(editor, USERS) && has(editor, "pillar-12")),
        _ => {}
    });
}

#[test]
fn a_script_says_where_it_runs_and_follows_changes() {
    const BELL_FILE: &str = "scripts/bell.luau";
    const VIEW_FILE: &str = "view-scripts/speed.luau";
    const NOBODY: &str = "No entity of this map uses this script.";
    const RUNS: &str = "Runs on this map in the game of each player";
    let mut project = project("script-follows");
    project.write_file(VIEW_FILE, "function draw() end\n");
    project.write_file("view-scripts/other.luau", "function draw() end\n");
    let mut events = show_files(5);
    events.extend(open_file(30, BELL_FILE));
    events.extend(left(60, on("view-scripts")));
    events.extend(open_file(70, VIEW_FILE));
    project.open(130, events, |project, frame, editor| match frame {
        45 => {
            assert!(has(editor, NOBODY));
            project.add("entity bell");
        }
        65 => {
            assert!(has(editor, USERS) && has(editor, "Show unnamed, line 10"));
            keep_picture(editor, "bell");
        }
        // A map that chooses nothing has every view script.
        90 => {
            assert!(has(editor, RUNS));
            let settings = project.workspace.join("game/isotope.toml");
            let text = fs::read_to_string(&settings).unwrap();
            let chosen = "\n[maps.\"maps/test.map\"]\nview_scripts = [\"other\"]\n";
            fs::write(settings, text + chosen).unwrap();
        }
        129 => assert!(has(editor, "Doesn't run on this map")),
        _ => {}
    });
}
