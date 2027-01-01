// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes and changes the texts of a project in the panel "Files".

mod editor;

use editor::*;
use isotope_editor::window::Editor;
use platform_api::{Event, Key};
use render_api::Image;
use serde_json::json;
use std::fs;

const MENU: &str = "menus/main.toml";
/// What the panel writes into a new menu.
const FIRST: &str = "[[panels]]\n\n[[panels.parts]]\nkind = \"button\"\ntext = \"Go on\"\n\
                     does = \"close\"\n";
const RED: &str = "background = { color = \"#ff0000\" }\npanels = [{}]";
/// Nothing else in the window has this color.
const PURE_RED: [u8; 3] = [255, 0, 0];

fn read(project: &Project) -> String {
    fs::read_to_string(project.workspace.join("game").join(MENU)).unwrap_or_default()
}

fn has(editor: &Editor, text: &str) -> bool {
    editor.place_of(text).is_ok()
}

fn red(image: &Image) -> usize {
    let pixels = image.rgba.as_chunks::<4>().0.iter();
    pixels.filter(|pixel| pixel[..3] == PURE_RED).count()
}

/// Replaces what is in the text. `write` knows only one line.
fn rewrite(at: u32, before: &'static str, text: &'static str) -> Vec<(u32, Event)> {
    let (first, rest) = text.split_once('\n').unwrap();
    let mut events = write(at, on(before), first);
    events.extend(press(at + 4, Key::Enter));
    events.extend(rest.chars().map(|c| (at + 4, Event::Typed(c))));
    events
}

fn save_key(at: u32) -> Vec<(u32, Event)> {
    vec![
        (at, key(Key::Control, true)),
        (at, Event::Shortcut('S')),
        (at, key(Key::Control, false)),
    ]
}

/// Opens the panel and makes a menu, until frame 40.
fn make_menu() -> Vec<(u32, Event)> {
    let mut events = menu(5, "View", "Files");
    events.extend(write(20, on("Name"), "main"));
    events.extend(left(30, on("Create")));
    events
}

/// Runs the events, and keeps a picture of these frames.
fn run(
    test: &str,
    events: Vec<(u32, Event)>,
    frames: &[u32],
    mut at: impl FnMut(&mut Project, u32, &mut Editor),
) -> Vec<Image> {
    let mut project = Project::new(test);
    let mut pictures = Vec::new();
    let end = frames.last().unwrap() + 1;
    project.open(end, events, |project, frame, editor| {
        if frames.contains(&frame) {
            let image = picture(editor);
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&image, &format!("{folder}/{test}-{frame}.png"));
            }
            pictures.push(image);
        }
        at(project, frame, editor);
    });
    pictures
}

#[test]
fn a_menu_is_made_and_repaired_and_its_picture_follows() {
    let mut events = make_menu();
    events.extend(write(50, on(FIRST), "background = 5"));
    events.extend(save_key(60));
    events.extend(rewrite(80, "background = 5", RED));
    events.extend(left(90, on("Save")));
    let pictures = run("files-menu", events, &[49, 75, 110], |project, frame, _| {
        let text = read(project);
        match frame {
            0..=30 => assert_eq!(text, "", "{frame}"),
            40..=90 => assert_eq!(text, FIRST, "{frame}"),
            110 => assert_eq!(text, format!("{RED}\n")),
            _ => {}
        }
    });
    let [made, _, repaired] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert_eq!(red(made), 0);
    assert!(red(repaired) > 1000, "{}", red(repaired));
}

#[test]
fn a_mistake_says_where_it_is_and_loses_nothing() {
    let mut events = make_menu();
    events.extend(write(50, on(FIRST), "background = 5"));
    events.extend(save_key(60));
    // Another file and back.
    events.extend(left(80, on("isotope.toml")));
    events.extend(left(100, on("main.toml (not saved)")));
    let mut why = None;
    run("files-mistake", events, &[70, 119], |_, frame, editor| {
        match frame {
            70 => {
                why = editor.refused().map(String::from);
                let why = why.as_ref().unwrap();
                assert!(why.starts_with("game/menus/main.toml, line 1: "), "{why}");
            }
            // The bottom of the window has other things to say by then.
            95 => assert!(!has(editor, "background = 5")),
            119 => editor.place_of("background = 5").map(drop).unwrap(),
            _ => {}
        }
    });
}

#[test]
fn an_agent_and_a_person_change_the_same_file() {
    let (first, theirs) = ("# first\npanels = [{}]\n", "# theirs\npanels = [{}]\n");
    let (mine, last) = ("# mine\npanels = [{}]", "# last\npanels = [{}]\n");
    let agent = |project: &mut Project, lines: &str| {
        let input = json!({ "folder": "game", "file": MENU });
        let revision = project.run("read-file", input)["revision"].clone();
        let lines: Vec<_> = lines.lines().collect();
        project.run(
            "write-file",
            json!({ "folder": "game", "file": MENU, "lines": lines, "revision": revision }),
        );
    };
    let mut events = make_menu();
    events.extend(rewrite(60, first, mine));
    events.extend(save_key(80));
    events.extend(left(90, on("Keep mine")));
    events.extend(left(100, on("Save")));
    events.extend(left(120, on("Undo save")));
    events.extend(write(140, on(theirs), "# more"));
    events.extend(left(160, on("Take theirs")));
    run(
        "files-agent",
        events,
        &[79, 180],
        |project, frame, editor| {
            match frame {
                // Nothing is unsaved, so the panel follows.
                45 => agent(project, first),
                70 => agent(project, theirs),
                // Ctrl+S has not replaced it.
                89 => {
                    assert_eq!(read(project), theirs);
                    assert!(has(editor, mine));
                }
                115 => {
                    assert_eq!(read(project), format!("{mine}\n"));
                    assert!(!has(editor, "Keep mine"));
                }
                135 => assert_eq!(read(project), theirs),
                150 => agent(project, last),
                180 => {
                    assert_eq!(read(project), last);
                    assert!(has(editor, last) && !has(editor, "Take theirs"));
                }
                _ => {}
            }
        },
    );
}

#[test]
fn the_window_rests_while_nothing_changes() {
    let mut drawn = 0;
    run("files-rest", make_menu(), &[90], |project, frame, _| {
        if frame == 60 {
            drawn = project.drawn;
        }
        assert!(frame < 60 || project.drawn == drawn, "{frame}");
    });
    assert!(drawn > 0);
}

#[test]
fn a_deleted_file_can_be_made_again() {
    let mut events = make_menu();
    events.extend(left(70, on("Save")));
    run(
        "files-deleted",
        events,
        &[90],
        |project, frame, _| match frame {
            50 => fs::remove_file(project.workspace.join("game").join(MENU)).unwrap(),
            90 => assert_eq!(read(project), FIRST),
            _ => {}
        },
    );
}

#[test]
fn every_kind_begins_with_a_file_that_works() {
    let mut project = Project::new("files-kinds");
    for kind in project_texts::KINDS {
        let (file, text) = kind.new_file("first");
        let lines: Vec<_> = text.lines().collect();
        let input = json!({ "folder": "game", "file": file, "lines": lines });
        project.run("write-file", input);
    }
    let list = project.run("list-files", json!({ "folder": "game" }));
    let count = list["files"].as_array().unwrap().len();
    assert_eq!(count, project_texts::KINDS.len() + 1, "{list:#}");
}

#[test]
fn text_is_copied_from_one_field_into_another() {
    let shortcuts = |at, letters: &[char]| {
        let mut events = vec![(at, key(Key::Control, true))];
        for &letter in letters {
            events.push((at, key(Key::Letter(letter), true)));
            events.push((at, Event::Shortcut(letter)));
            events.push((at, key(Key::Letter(letter), false)));
        }
        events.push((at, key(Key::Control, false)));
        events
    };
    let mut events = make_menu();
    events.extend(write(50, on(FIRST), "second"));
    events.extend(shortcuts(60, &['A', 'C', 'X']));
    // Into the name of a new file.
    events.extend(left(65, on("Name")));
    events.extend(shortcuts(70, &['V', 'V']));
    events.extend(left(75, on("Create")));
    let made = |project: &Project| project.workspace.join("game/menus/secondsecond.toml");
    let at = |project: &mut Project, frame, _: &mut Editor| match frame {
        74 => assert!(!made(project).exists()),
        94 => assert!(made(project).exists()),
        _ => {}
    };
    run("files-paste", events, &[94], at);
}

#[test]
fn texts_and_scripts_get_colors() {
    // What the panel gives texts in quotes. Edges of letters are mixed with what is behind.
    let quoted = |image: &Image| {
        let pixels = image.rgba.as_chunks::<4>().0.iter();
        let is_near = |pixel: &&[u8; 4]| {
            let wanted = [224, 168, 120];
            pixel.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 12)
        };
        pixels.filter(is_near).count()
    };
    let mut events = make_menu();
    events.extend(left(60, on("isotope.toml")));
    events.extend(left(80, on("a.luau")));
    let pictures = run("files-colors", events, &[4, 49, 99], |project, frame, _| {
        if frame == 50 {
            let lines = ["function draw()", "    log(\"a door\")", "end"];
            let input = json!({ "folder": "game", "file": "view-scripts/a.luau", "lines": lines });
            project.run("write-file", input);
        }
    });
    let [closed, menu, script] = [0, 1, 2].map(|i| quoted(&pictures[i]));
    assert!(
        menu > closed + 20 && script > closed + 10,
        "{closed}, {menu}, {script}"
    );
}
