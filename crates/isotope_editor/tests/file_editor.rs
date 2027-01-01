// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes the texts of a project in tabs beside the 3D view.

mod editor;

use editor::*;
use isotope_editor::window::Editor;
use platform_api::{Event, Key};
use render_api::Image;
use serde_json::json;
use std::fs;

const MENU: &str = "menus/main.toml";
/// What it says before the window opens.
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

/// Opens the panel and the menu, until frame 40.
fn open_menu() -> Vec<(u32, Event)> {
    let mut events = show_files(5);
    events.extend(left(20, on("menus")));
    events.extend(open_file(30, MENU));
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
    project.write_file(MENU, FIRST);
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
fn a_menu_is_repaired_and_its_picture_follows() {
    let mut events = open_menu();
    events.extend(write(50, on(FIRST), "background = 5"));
    events.extend(save_key(60));
    events.extend(rewrite(80, "background = 5", RED));
    events.extend(left(90, on("Save")));
    let pictures = run("files-menu", events, &[49, 75, 110], |project, frame, _| {
        let text = read(project);
        match frame {
            0..=90 => assert_eq!(text, FIRST, "{frame}"),
            110 => assert_eq!(text, format!("{RED}\n")),
            _ => {}
        }
    });
    let [first, _, repaired] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert_eq!(red(first), 0);
    assert!(red(repaired) > 1000, "{}", red(repaired));
}

#[test]
fn a_mistake_says_where_it_is_and_loses_nothing() {
    let mut events = open_menu();
    events.extend(write(50, on(FIRST), "background = 5"));
    events.extend(save_key(60));
    // Another file and back.
    events.extend(open_file(80, "isotope.toml"));
    events.extend(open_file(100, "menus/main.toml (not saved)"));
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
            119 => {
                editor.place_of("background = 5").map(drop).unwrap();
                // Below the text, with what to do about it.
                let why = format!("{}\nwrite a table", why.as_ref().unwrap());
                assert!(has(editor, &why), "{why}");
            }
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
    let mut events = open_menu();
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
    run("files-rest", open_menu(), &[90], |project, frame, _| {
        if frame == 60 {
            drawn = project.drawn;
        }
        assert!(frame < 60 || project.drawn == drawn, "{frame}");
    });
    assert!(drawn > 0);
}

#[test]
fn a_deleted_file_can_be_made_again() {
    let mut events = open_menu();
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
fn a_deleted_file_with_new_text_is_saved_with_the_keys() {
    let mut events = open_menu();
    events.extend(write(40, on(FIRST), "panels = [{}]"));
    events.extend(save_key(70));
    let gone = |project: &mut Project, frame: u32, _: &mut Editor| match frame {
        50 => fs::remove_file(project.workspace.join("game").join(MENU)).unwrap(),
        90 => assert_eq!(read(project), "panels = [{}]\n"),
        _ => {}
    };
    run("files-deleted-keys", events, &[90], gone);
}

#[test]
fn text_is_copied_from_one_file_into_another() {
    const OTHER: &str = "scripts/other.luau";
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
    let mut events = open_menu();
    events.extend(write(50, on(FIRST), "-- second"));
    events.extend(shortcuts(60, &['A', 'C', 'X']));
    events.extend(open_file(70, OTHER));
    events.extend(left(80, on("-- other\n")));
    events.extend(shortcuts(90, &['A', 'V', 'V']));
    let at = |project: &mut Project, frame, editor: &mut Editor| match frame {
        0 => project.write_file(OTHER, "-- other\n"),
        100 => assert!(has(editor, "-- second-- second")),
        _ => {}
    };
    run("files-paste", events, &[100], at);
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
    let mut events = open_menu();
    events.extend(left(70, on("view-scripts")));
    events.extend(open_file(80, "view-scripts/a.luau"));
    let pictures = run("files-colors", events, &[4, 49, 99], |project, frame, _| {
        if frame == 50 {
            let text = "function draw()\n    log(\"a door\")\nend\n";
            project.write_file("view-scripts/a.luau", text);
        }
    });
    let [closed, menu, script] = [0, 1, 2].map(|i| quoted(&pictures[i]));
    assert!(
        menu > closed + 20 && script > closed + 10,
        "{closed}, {menu}, {script}"
    );
}

#[test]
fn a_click_on_a_mistake_goes_to_its_line() {
    // Far below what can be seen.
    let lines = "#\n".repeat(68);
    let wide = format!("# {}", "wide ".repeat(60));
    let text = |line| format!("panels = [{{}}]\n{lines}{line}\n{wide}\n{lines}");
    let mut events = show_files(5);
    events.extend(left(20, on("menus")));
    events.extend(open_file(30, MENU));
    // Any change, so that it can be saved.
    events.extend(left(42, [400.0, 300.0]));
    events.push((46, Event::Typed('#')));
    events.extend(save_key(50));
    // The mistake, which is below the text.
    events.extend(left(60, [400.0, 608.0]));
    events.push((70, Event::Typed('#')));
    events.extend(save_key(75));
    let at = |project: &mut Project, frame, _: &mut Editor| match frame {
        0 => project.write_file(MENU, &text("background = 5")),
        100 => assert!(read(project).contains("\n#background = 5\n")),
        _ => {}
    };
    run("files-line", events, &[49, 59, 69, 100], at);
}
