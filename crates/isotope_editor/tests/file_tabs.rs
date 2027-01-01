// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens files of a project in tabs beside the 3D view, and never loses what people write.

mod editor;

use editor::*;
use editor_api::{Open, Panel, Panels, Request, egui};
use isotope_editor::window::Editor;
use modules::{Module, RegisterError, Registry};
use platform_api::{Event, Key, MouseButton};
use serde_json::{Value, json};
use std::fs;

const A: &str = "texts/a.toml";
const B: &str = "texts/b.toml";
const OLD: &str = "name = \"old\"\n";
const NEW: &str = "name = \"new\"\n";

/// One button to open each file, and others to rename and delete the first one.
#[derive(Default)]
struct Buttons {
    opens: Option<String>,
    revision: String,
}

impl Panel for Buttons {
    fn name(&self) -> &str {
        "Buttons"
    }

    fn draw(&mut self, ui: &mut egui::Ui, open: &Open, requests: &mut Vec<Request>) {
        for file in [A, B] {
            if ui.button(format!("Open {file}")).clicked() {
                self.opens = Some(file.into());
            }
        }
        let inputs = [
            ("Read", "read-file", json!({})),
            ("Rename", "rename-file", json!({ "to": "texts/c.toml" })),
            ("Erase", "delete-file", json!({ "revision": self.revision })),
        ];
        for (text, command, mut input) in inputs {
            if ui.button(text).clicked() {
                input["folder"] = open.folder.into();
                input["file"] = A.into();
                let command = command.into();
                requests.push(Request { command, input });
            }
        }
    }

    fn answer(&mut self, request: &Request, result: Result<&Value, &commands::Error>) {
        if request.command == "read-file" {
            self.revision = result.unwrap()["revision"].as_str().unwrap().into();
        }
    }

    fn take_file(&mut self) -> Option<String> {
        self.opens.take()
    }
}

struct ButtonsModule;

impl Module for ButtonsModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "buttons",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let panel = Box::<Buttons>::default();
        registry.slot::<Panels>().0.push(panel);
        Ok(())
    }
}

fn project(test: &str) -> Project {
    let mut project = Project::new(test);
    for file in [A, B] {
        let input = json!({ "folder": "game", "file": file, "lines": ["name = \"old\""] });
        project.run("write-file", input);
    }
    project
}

fn read(project: &Project, file: &str) -> String {
    fs::read_to_string(project.workspace.join("game").join(file)).unwrap()
}

/// Opens the panel, and both files with A in front. The next events can come at 40.
fn both() -> Vec<(u32, Event)> {
    let mut events = menu(2, "View", "Buttons");
    events.extend(left(15, on("Open texts/b.toml")));
    events.extend(left(22, on("Open texts/a.toml")));
    events
}

/// Replaces all of the file in front. It takes 6 frames.
fn write_all(at: u32, text: &'static str) -> Vec<(u32, Event)> {
    write(at, [600.0, 250.0], text)
}

fn shortcut(at: u32, letter: char) -> Vec<(u32, Event)> {
    let key = |pressed| Event::Key {
        key: Key::Control,
        pressed,
    };
    vec![
        (at, key(true)),
        (at, Event::Shortcut(letter)),
        (at, key(false)),
    ]
}

fn has(editor: &Editor, text: &str) -> bool {
    editor.place_of(text).is_ok()
}

/// Plays the events until this frame, and saves pictures of some.
fn play(
    project: &mut Project,
    name: &str,
    frames: u32,
    events: Vec<(u32, Event)>,
    mut at: impl FnMut(&mut Project, u32, &mut Editor),
) {
    let added: [&dyn Module; 1] = [&ButtonsModule];
    project.open_adding(
        &added,
        Some("game"),
        frames,
        events,
        |project, frame, editor| {
            if frame > 0
                && frame % 10 == 0
                && let Ok(folder) = std::env::var("PICTURES")
            {
                save(&picture(editor), &format!("{folder}/{name}-{frame}.png"));
            }
            at(project, frame, editor);
        },
    );
}

#[test]
fn a_file_opens_in_front_of_the_map_and_closes() {
    let mut project = project("tabs-open");
    let mut events = both();
    events.extend(left(40, on("3D view")));
    events.extend(left(50, on("b.toml")));
    events.extend(shortcut(60, 'W'));
    events.extend(click(70, 0.0, 0.0, MouseButton::Middle));
    let at = events.len() - 3;
    let [x, y] = on("a.toml");
    events[at].1 = Event::PointerMoved { x, y };
    play(&mut project, "open", 80, events, |_, frame, editor| {
        let is_open = (18..40).contains(&frame) || (54..73).contains(&frame);
        if ![17, 18, 19, 40, 41, 42, 43, 53, 54, 55, 71, 72, 73, 74].contains(&frame) {
            assert_eq!(has(editor, "Save"), is_open, "{frame}");
        }
        match frame {
            35 => assert!(has(editor, "a.toml") && has(editor, "b.toml")),
            65 => assert!(!has(editor, "b.toml")),
            79 => assert!(!has(editor, "3D view")),
            _ => {}
        }
    });
}

#[test]
fn closing_a_file_asks_what_to_do_with_unsaved_text() {
    for (name, answer, is_open, expected) in [
        ("save", Some("Save"), false, NEW),
        ("dont-save", Some("Don't save"), false, OLD),
        ("cancel", Some("Cancel"), true, OLD),
        ("escape", None, true, OLD),
    ] {
        let mut project = project(&format!("tabs-close-{name}"));
        let mut events = both();
        events.extend(write_all(40, "name = \"new\""));
        events.extend(left(50, on("Close a.toml")));
        events.extend(match answer {
            Some(answer) => left(62, on(answer)),
            None => press(62, Key::Escape),
        });
        play(&mut project, name, 75, events, |project, frame, editor| {
            if frame == 60 {
                assert!(has(editor, "Save changes to a.toml?"));
                assert_eq!(read(project, A), OLD);
            }
            if frame == 74 {
                assert!(!has(editor, "Save changes to a.toml?"));
                assert_eq!(has(editor, "a.toml"), is_open, "{name}");
            }
        });
        assert_eq!(read(&project, A), expected, "{name}");
    }
}

#[test]
fn a_file_with_a_mistake_stays_open() {
    let mut project = project("tabs-mistake");
    let mut events = both();
    events.extend(write_all(40, "["));
    events.extend(left(48, on("b.toml")));
    events.extend(write_all(54, "name = \"new\""));
    events.extend(left(61, on("3D view")));
    events.push((66, Event::CloseRequested));
    // It asks again, and nothing hangs.
    events.push((72, Event::CloseRequested));
    events.extend(left(74, on("Save all")));
    let mut last = 0;
    play(
        &mut project,
        "mistake",
        90,
        events,
        |project, frame, editor| {
            last = frame;
            match frame {
                70 | 73 => assert!(has(editor, "Save changes to 2 files?")),
                89 => {
                    assert!(has(editor, "Save") && !has(editor, "Save all"));
                    assert_eq!(read(project, B), NEW);
                    assert!(editor.refused().unwrap().contains(A));
                }
                _ => {}
            }
        },
    );
    assert_eq!((last, &*read(&project, A)), (89, OLD));
}

#[test]
fn closing_the_window_asks_first() {
    for (name, answer, is_over, expected) in [
        ("window-save", "Save", true, NEW),
        ("window-dont", "Don't save", true, OLD),
        ("window-cancel", "Cancel", false, OLD),
    ] {
        let mut project = project(name);
        let mut events = both();
        events.extend(write_all(40, "name = \"new\""));
        events.push((50, Event::CloseRequested));
        events.extend(left(55, on(answer)));
        let mut last = 0;
        play(&mut project, name, 70, events, |_, frame, _| last = frame);
        assert_eq!(last < 60, is_over, "{name}");
        assert_eq!(read(&project, A), expected, "{name}");
    }
}

#[test]
fn another_project_opens_after_the_question() {
    for (name, answer, is_other, expected) in [
        ("other-save", "Save", true, NEW),
        ("other-dont", "Don't save", true, OLD),
        ("other-cancel", "Cancel", false, OLD),
    ] {
        let mut project = project(name);
        let other = json!({ "folder": "other", "author": "Ada" });
        project.run("create-project", other);
        let mut events = both();
        events.extend(write_all(40, "name = \"new\""));
        events.extend(menu(50, "File", "Open project"));
        events.extend(left(62, on("other")));
        events.extend(left(72, on(answer)));
        play(&mut project, name, 95, events, |_, frame, editor| {
            if frame == 94 {
                assert_eq!(has(editor, "a.toml"), !is_other, "{name}");
            }
        });
        assert_eq!(read(&project, A), expected, "{name}");
    }
}

#[test]
fn deleting_asks_the_person_first() {
    for (name, answer) in [("delete", "Delete"), ("keep", "Cancel")] {
        let mut project = project(&format!("tabs-{name}"));
        let mut events = both();
        events.extend(left(35, on("Read")));
        events.extend(left(42, on("Erase")));
        events.extend(left(52, on(answer)));
        play(&mut project, name, 65, events, |project, frame, editor| {
            let is_there = project.workspace.join("game").join(A).exists();
            let is_kept = name == "keep";
            match frame {
                50 => assert!(is_there && has(editor, "Delete texts/a.toml?")),
                64 => {
                    assert_eq!((is_there, has(editor, "a.toml")), (is_kept, is_kept));
                    assert_eq!(editor.refused(), None);
                }
                _ => {}
            }
        });
    }
}

#[test]
fn a_tab_follows_a_new_name_with_what_is_unsaved() {
    let mut project = project("tabs-rename");
    let mut events = both();
    events.extend(write_all(35, "name = \"new\""));
    events.extend(left(45, on("Rename")));
    // The text has no keyboard focus.
    events.extend(shortcut(55, 'S'));
    play(&mut project, "rename", 65, events, |_, frame, editor| {
        if frame == 53 {
            assert!(has(editor, "c.toml") && !has(editor, "a.toml"));
        }
    });
    assert_eq!(read(&project, "texts/c.toml"), NEW);
}

#[test]
fn keys_are_not_for_the_map_behind_a_file() {
    let mut project = project("tabs-keys");
    project.add("box min 3 3 0  max 4 4 1  texture crate");
    let before = project.map();
    let mut events = menu(2, "View", "Buttons");
    events.extend(left(10, on("Select")));
    events.extend(left(15, on("door hall")));
    events.extend(left(20, on("Open texts/a.toml")));
    for (i, key) in [Key::Delete, Key::Backspace, Key::Letter('F')]
        .into_iter()
        .enumerate()
    {
        events.extend(press(30 + i as u32, key));
    }
    events.extend(shortcut(34, 'Z'));
    events.extend(click(36, 600.0, 400.0, MouseButton::Right));
    // The same, once the map is in front again.
    events.extend(left(45, on("Select")));
    events.extend(press(55, Key::Letter('F')));
    events.extend(press(60, Key::Delete));
    let mut eyes = Vec::new();
    play(
        &mut project,
        "keys",
        75,
        events,
        |project, frame, editor| {
            eyes.push(editor.eye());
            match frame {
                44 => {
                    assert_eq!(project.map(), before);
                    assert!(has(editor, "Save"));
                }
                54 => assert!(!has(editor, "Save")),
                _ => {}
            }
        },
    );
    assert_eq!(eyes[28], eyes[44]);
    assert_ne!(eyes[44], eyes[59]);
    assert!(!project.map().contains("entity door"));
}

#[test]
fn open_files_come_back_with_the_project() {
    let mut project = project("tabs-again");
    let mut events = both();
    events.push((35, Event::CloseRequested));
    play(&mut project, "before", 50, events, |_, _, _| {});
    let layout = project.workspace.join("game/.isotope/window-layout.toml");
    let text = fs::read_to_string(&layout).unwrap();
    let text = text.replace("open_files = [", "open_files = [\"../../secret\", \"\", ");
    assert!(text.contains("secret") && text.contains(A));
    fs::write(&layout, text).unwrap();
    fs::remove_file(project.workspace.join("game").join(B)).unwrap();
    play(&mut project, "again", 20, Vec::new(), |_, frame, editor| {
        if frame == 19 {
            assert!(has(editor, "3D view") && has(editor, "a.toml"));
            assert!(!has(editor, "b.toml") && !has(editor, "Save"));
        }
    });
}
