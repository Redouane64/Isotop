// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The list of files in the panel "Files": finding, making, renaming and copying them.

mod editor;

use editor::*;
use isotope_editor::window::Editor;
use platform_api::{Event, Key, MouseButton};
use project_texts::KINDS;
use script_api::Languages;
use serde_json::json;
use std::fs;

fn has(editor: &Editor, text: &str) -> bool {
    editor.place_of(text).is_ok()
}

fn right(at: u32, [x, y]: [f32; 2]) -> Vec<(u32, Event)> {
    click(at, x, y, MouseButton::Right)
}

/// Six frames that choose something in the menu of a right click.
fn choose(at: u32, row: &'static str, entry: &'static str) -> Vec<(u32, Event)> {
    let mut events = right(at, on(row));
    events.extend(left(at + 5, on(entry)));
    events
}

/// Every kind of file with the name `first`, as the panel would make it.
fn make_all(project: &mut Project) {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let languages: Languages = registry.take().unwrap();
    for kind in KINDS {
        let scripts = |folder: &str, name: &str| {
            let new = languages.beginnings(folder, name).into_iter();
            let new = new.map(|(ending, text)| (format!("{folder}/{name}.{ending}"), text));
            new.collect()
        };
        let files = kind.new_files("first", scripts);
        assert!(!files.is_empty(), "{}", kind.name);
        for (file, text) in files {
            let lines: Vec<_> = text.lines().collect();
            let input = json!({ "folder": "game", "file": file, "lines": lines });
            let answer = project.run("write-file", input);
            // A new translation has no texts yet, which is a warning.
            if file.contains("scripts/") {
                assert_eq!(answer["warnings"], json!([]), "{file}");
            }
        }
    }
}

/// Opens the panel first, and keeps a picture of these frames if someone wants to see them.
fn run(
    project: &mut Project,
    test: &str,
    events: Vec<(u32, Event)>,
    frames: &[u32],
    mut at: impl FnMut(&mut Project, u32, &mut Editor),
) {
    let mut all = menu(5, "View", "Files");
    all.extend(events);
    let end = frames.last().unwrap() + 1;
    project.open(end, all, |project, frame, editor| {
        if let Ok(folder) = std::env::var("PICTURES")
            && frames.contains(&frame)
        {
            save(&picture(editor), &format!("{folder}/{test}-{frame}.png"));
        }
        at(project, frame, editor);
    });
}

#[test]
fn every_kind_begins_with_a_file_that_works() {
    let mut project = Project::new("explorer-kinds");
    make_all(&mut project);
    let list = project.run("list-files", json!({ "folder": "game" }));
    let count = list["files"].as_array().unwrap().len();
    assert_eq!(count, KINDS.len() + 1, "{list:#}");
}

#[test]
fn a_script_is_made_and_opens() {
    let mut project = Project::new("explorer-new");
    let mut events = left(20, on("+ New file"));
    events.extend("rack.luau\n".trim().chars().map(|c| (26, Event::Typed(c))));
    events.extend(press(30, Key::Enter));
    // Once more, which is a mistake, and then another name.
    events.extend(choose(50, "scripts", "New script"));
    events.extend("rack".chars().map(|c| (60, Event::Typed(c))));
    events.extend(press(62, Key::Enter));
    events.extend("-2".chars().map(|c| (70, Event::Typed(c))));
    events.extend(left(76, on("Create")));
    let (first, second) = ("game/scripts/rack.luau", "game/scripts/rack-2.luau");
    run(
        &mut project,
        "explorer-new",
        events,
        &[28, 45, 68, 90],
        |project, frame, editor| {
            let is_there = |file: &str| project.workspace.join(file).exists();
            match frame {
                45 => assert!(is_there(first) && has(editor, "Save")),
                68 => assert!(has(editor, "There is already a file scripts/rack.luau")),
                90 => assert!(is_there(second) && !has(editor, "Create")),
                _ => {}
            }
        },
    );
    let text = fs::read_to_string(project.workspace.join(first)).unwrap();
    assert!(text.contains("entity_type(\"rack\""), "{text}");
}

#[test]
fn folders_open_and_a_search_finds_files_in_closed_ones() {
    let mut project = Project::new("explorer-search");
    make_all(&mut project);
    let menu = "menus/first.toml";
    let mut events = left(20, on("menus"));
    events.extend(left(30, on("menus")));
    events.extend(write(40, on("Search files"), "FIRST toml"));
    events.extend(write(50, on("Search files"), "nothing"));
    events.extend(left(60, on("Clear the search")));
    let seen = [18, 28, 38, 48, 58, 68];
    run(
        &mut project,
        "explorer-search",
        events,
        &seen,
        |_, frame, editor| match frame {
            18 | 38 | 68 => {
                assert!(
                    has(editor, "scripts/first.luau") && !has(editor, menu),
                    "{frame}"
                );
            }
            28 => assert!(has(editor, menu)),
            48 => assert!(has(editor, menu) && !has(editor, "scripts/first.luau")),
            58 => assert!(has(editor, "No file has this name") && !has(editor, "scripts")),
            _ => {}
        },
    );
}

#[test]
fn files_get_other_names_and_copies() {
    let mut project = Project::new("explorer-names");
    make_all(&mut project);
    let mut events = choose(20, "scripts/first.luau", "Rename");
    events.extend("second".chars().map(|c| (35, Event::Typed(c))));
    events.extend(press(37, Key::Enter));
    events.extend(choose(50, "scripts/second.luau", "Copy"));
    events.extend(press(67, Key::Enter));
    // Escape leaves the name as it is.
    events.extend(choose(80, "scripts/second.luau", "Rename"));
    events.extend("third".chars().map(|c| (95, Event::Typed(c))));
    events.extend(press(97, Key::Escape));
    // The game looks for this one.
    events.extend(choose(110, "settings.toml", "Rename"));
    run(
        &mut project,
        "explorer-names",
        events,
        &[28, 33, 48, 65, 78, 108, 118],
        |project, frame, editor| {
            let is_there = |name: &str| {
                let file = format!("game/scripts/{name}.luau");
                project.workspace.join(file).exists()
            };
            match frame {
                48 => assert!(is_there("second") && !is_there("first")),
                78 => assert!(is_there("second-2") && is_there("second") && has(editor, "Save")),
                108 => assert!(has(editor, "scripts/second.luau") && !is_there("third")),
                _ => {}
            }
        },
    );
}

#[test]
fn a_deleted_file_can_be_brought_back() {
    let mut project = Project::new("explorer-delete");
    make_all(&mut project);
    let mut events = choose(20, "scripts/first.luau", "Delete");
    events.extend(left(40, on("Cancel")));
    events.extend(choose(50, "scripts/first.luau", "Delete"));
    events.extend(left(70, on("Delete")));
    events.extend(left(90, on("Bring back")));
    run(
        &mut project,
        "explorer-delete",
        events,
        &[38, 48, 88, 110],
        |project, frame, editor| {
            let is_there = project.workspace.join("game/scripts/first.luau").exists();
            match frame {
                38 => assert!(is_there && has(editor, "Delete scripts/first.luau?")),
                48 => assert!(is_there && !has(editor, "Delete scripts/first.luau?")),
                88 => assert!(!is_there && !has(editor, "scripts/first.luau")),
                110 => assert!(is_there && has(editor, "scripts/first.luau")),
                _ => {}
            }
        },
    );
}

#[test]
fn only_what_the_map_uses_is_shown() {
    let mut project = Project::new("explorer-used");
    make_all(&mut project);
    let mut events = left(20, on("Used by this map"));
    events.extend(left(70, on("All files")));
    run(
        &mut project,
        "explorer-used",
        events,
        &[38, 60, 78],
        |project, frame, editor| {
            let is_shown = has(editor, "scripts/first.luau");
            match frame {
                38 => {
                    assert!(!is_shown && !has(editor, "materials") && has(editor, "texts"));
                    project.add("entity first");
                }
                60 => assert!(is_shown && !has(editor, "materials")),
                78 => assert!(is_shown && has(editor, "materials")),
                _ => {}
            }
        },
    );
}
