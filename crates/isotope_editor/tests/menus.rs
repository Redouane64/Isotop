// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The menu bar, with the mouse and with the keyboard alone.

mod editor;

use editor::*;
use isotope_editor::window::Editor;
use mcp::client::attend;
use platform_api::{Event, Key};
use serde_json::json;

const LINE: &str = "box min 3 5 0  max 5 6 2  texture crate";
const OPENS: Key = Key::Function(10);

/// One key for every second frame.
fn presses(at: u32, keys: &[Key]) -> Vec<(u32, Event)> {
    let keys = keys.iter().zip((at..).step_by(2));
    keys.flat_map(|(key, at)| press(at, *key)).collect()
}

fn has(editor: &Editor, text: &str) -> bool {
    editor.place_of(text).is_ok()
}

#[test]
fn every_menu_opens_with_what_belongs_there() {
    let mut project = Project::new("titles");
    let menus = [
        ("File", ["Open project", "New project", "Open map"]),
        ("Edit", ["Undo", "Redo", "Undo"]),
        ("View", ["2D views", "Reset layout", "Look at the change"]),
        ("Play", ["Play here", "200 ms", "10%"]),
        (
            "Agents",
            [
                "Let agents connect",
                "Connect Claude Code",
                "Copy settings for other agents",
            ],
        ),
        ("Help", ["Look around", "Open a menu", "Show crash reports"]),
    ];
    let titles = menus.iter().enumerate();
    let events = titles.flat_map(|(i, (title, _))| {
        let at = 10 * i as u32 + 3;
        // The pointer alone goes from one open menu to the next.
        let clicks = if i == 0 { 3 } else { 1 };
        left(at, on(title)).into_iter().take(clicks)
    });
    let events = events.collect();
    project.open(60, events, |_, frame, editor| {
        if frame % 10 == 9 {
            let (_, entries) = menus[frame as usize / 10];
            for entry in entries {
                editor.place_of(entry).unwrap();
            }
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&picture(editor), &format!("{folder}/titles-{frame}.png"));
            }
        }
    });
}

#[test]
fn what_cannot_be_used_does_nothing() {
    let mut project = Project::new("gray");
    // The pointer waits a second before it clicks.
    let mut events = menu(5, "Edit", "Undo");
    events[4..].iter_mut().for_each(|(at, _)| *at += 10);
    events.extend(menu(25, "Edit", "Redo"));
    project.open(40, events, |_, frame, editor| {
        // The command would say that there is nothing to take back.
        assert_eq!(editor.refused(), None);
        let why = "No command has changed this map, or everything was taken back";
        if frame == 18 {
            editor.place_of(why).unwrap();
        }
    });
}

#[test]
fn the_keyboard_alone_takes_a_change_back() {
    for opens in [OPENS, Key::Alt] {
        let mut project = Project::new("keys");
        project.add(LINE);
        let mut events = presses(10, &[opens, Key::Right, Key::Down, Key::Enter]);
        // Somebody's pointer rests on another title meanwhile.
        let [x, y] = on("Help");
        events.push((5, Event::PointerMoved { x, y }));
        let mut in_bar = None;
        project.open(30, events, |project, frame, editor| {
            // The menu has another one, in front of that beside the menus.
            let undo = editor.place_of("Undo").ok();
            match frame {
                9 => in_bar = undo,
                12 => assert!(has(editor, "Open project")),
                14 => assert!(undo != in_bar && !has(editor, "Open project")),
                29 => assert_eq!(undo, in_bar),
                _ => {}
            }
            assert_eq!(project.map().contains(LINE), frame < 17, "{frame}");
        });
    }
}

#[test]
fn the_keyboard_alone_opens_another_map() {
    let mut project = Project::new("other-map");
    let input = json!({ "folder": "game", "map": "maps/start.map" });
    let lines = project.run("read-map", input);
    assert!(lines["line_count"].as_u64() > Some(0));
    let down = [Key::Down; 3];
    // Into the list, whose first line is the start map.
    let keys = [&[OPENS][..], &down, &[Key::Right, Key::Enter]].concat();
    let mut seen = Vec::new();
    project.open(50, presses(10, &keys), |_, frame, editor| {
        if [9, 49].contains(&frame) {
            seen.push(picture(editor));
        }
        if frame == 49 {
            assert!(!has(editor, "Open map"));
        }
    });
    assert!(difference(&seen[0], &seen[1]) > 5000);
}

#[test]
fn a_menu_keeps_the_keys_to_itself() {
    let mut project = Project::new("own-keys");
    project.add(LINE);
    let mut events = presses(10, &[OPENS]);
    // They would take the change back, and start the game.
    let control = |pressed| key(Key::Control, pressed);
    events.extend([
        (14, control(true)),
        (14, Event::Shortcut('Z')),
        (14, control(false)),
    ]);
    events.extend(presses(16, &[Key::Function(5), Key::Escape]));
    // Alt with something else is not for the menus.
    events.extend([
        (30, key(Key::Alt, true)),
        (31, key(Key::Letter('X'), true)),
        (32, key(Key::Letter('X'), false)),
        (33, key(Key::Alt, false)),
    ]);
    project.open(40, events, |project, frame, editor| {
        editor.play_with("no-such-program".into());
        assert!(project.map().contains(LINE));
        assert_eq!(editor.refused(), None);
        assert_eq!(
            has(editor, "Open map"),
            (12..=19).contains(&frame),
            "{frame}"
        );
    });
}

#[test]
fn a_click_that_closes_a_menu_is_not_for_the_tool() {
    let mut project = Project::new("click-away");
    let before = project.map();
    let floor = [700.0, 560.0];
    let mut events = left(10, on("Place"));
    events.extend(left(20, on("File")));
    events.extend(left(30, floor));
    events.extend(left(40, floor));
    project.open(50, events, |project, frame, editor| match frame {
        29 => assert!(has(editor, "Open map")),
        39 => assert!(!has(editor, "Open map") && project.map() == before),
        49 => assert!(project.map() != before),
        _ => {}
    });
}

#[test]
fn nothing_covers_the_titles_in_a_narrow_window() {
    let mut project = Project::new("narrow-titles");
    let resized = |at, width| (at, Event::Resized { width, height: 720 });
    let mut events = menu(2, "Agents", "Let agents connect");
    events.extend([resized(10, 640), resized(20, 260)]);
    events.extend(menu(30, "Help", "Fly"));
    let (name, mut agent) = ("An agent whose name is rather long", None);
    let connected = "An agent whose name is r… is connected.";
    project.open(45, events, |project, frame, editor| {
        if let Ok(folder) = std::env::var("PICTURES") {
            save(&picture(editor), &format!("{folder}/narrow-{frame}.png"));
        }
        let play = has(editor, "Play: 1 player");
        match frame {
            0 => editor.announce_in(project.agents_folder()),
            9 => {
                wait_for_agents(editor, frame);
                let address = wait_for_address(&project.agents_folder());
                agent = Some(attend(&address, name).unwrap());
                wait_for_status(editor, frame, connected);
            }
            // Text at its full length would begin at the title of the last menu.
            19 => assert!(play && editor.place_of(connected).unwrap()[0] > 250.0 + 100.0),
            29 => assert!(!play),
            36 => assert!(has(editor, "Look around")),
            _ => {}
        }
    });
}

#[test]
fn delete_is_not_for_the_tool_while_its_menu_is_open() {
    let mut project = Project::new("delete-in-menu");
    project.add(LINE);
    let mut events = left(10, on("Select"));
    events.extend(left(20, [900.0, 420.0]));
    events.extend(left(30, on("Make entity")));
    for (at, key) in [(40, Key::Delete), (50, Key::Escape), (60, Key::Delete)] {
        events.extend(press(at, key));
    }
    project.open(70, events, |project, frame, editor| match frame {
        49 => assert!(has(editor, "door") && project.map().contains(LINE)),
        59 => assert!(!has(editor, "door") && project.map().contains(LINE)),
        69 => assert!(!project.map().contains(LINE)),
        _ => {}
    });
}
