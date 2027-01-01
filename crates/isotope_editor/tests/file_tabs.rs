// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens files of a project in tabs beside the 3D view, and never loses what people write.

mod editor;

use commands::{Command, Commands, Context};
use editor::*;
use editor_api::{FileEditor, FileEditors, Open, Panel, Panels, Request, egui};
use isotope_editor::window::Editor;
use modules::{Module, RegisterError, Registry};
use platform_api::{Event, Key, MouseButton};
use schemars::JsonSchema;
use serde::Deserialize;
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
        for file in [A, B, "settings.toml"] {
            if ui.button(format!("Open {file}")).clicked() {
                self.opens = Some(file.into());
            }
        }
        let inputs = [
            ("Read", "read-file", json!({})),
            ("Rename", "rename-file", json!({ "to": "texts/c.toml" })),
            ("Forget", "forget-all", json!({ "reason": "a test" })),
            ("Erase", "delete-file", json!({ "revision": self.revision })),
        ];
        for (text, command, mut input) in inputs {
            if ui.button(text).clicked() {
                if command != "forget-all" {
                    input["folder"] = open.folder.into();
                    input["file"] = A.into();
                }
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

/// Shows the settings instead of the usual one, with a button for the door of the map.
#[derive(Default)]
struct DoorEditor(Option<usize>);

impl FileEditor for DoorEditor {
    fn can_show(&self, file: &str) -> bool {
        file == "settings.toml"
    }

    fn draw(&mut self, ui: &mut egui::Ui, _: &str, _: &Open, _: &mut Vec<Request>) {
        if ui.button("The door").clicked() {
            self.0 = Some(0);
        }
    }

    fn unsaved(&self) -> Vec<String> {
        Vec::new()
    }

    fn save(&mut self, _: &str, _: &Open) -> Option<Request> {
        None
    }

    fn forget(&mut self, _: &str) {}

    fn rename(&mut self, _: &str, _: &str) {}

    fn take_entity(&mut self) -> Option<usize> {
        self.0.take()
    }
}

#[derive(Deserialize, JsonSchema)]
struct Forget {
    /// Why.
    #[expect(dead_code)]
    reason: String,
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
        let forget = |_: &mut Context, _: Forget| Ok(String::from("forgotten"));
        let about = "Forgets everything that the project remembers about earlier versions.";
        let forget = Command::needs_confirmation("forget-all", about, forget);
        registry.slot::<Commands>().register(forget)?;
        let panel = Box::<Buttons>::default();
        registry.slot::<Panels>().0.push(panel);
        let editors = registry.slot::<FileEditors>();
        editors.0.insert(0, Box::<DoorEditor>::default());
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
    write(at, [500.0, 185.0], text)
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

/// The keyboard is at Save, which the file behind the question has too.
fn answer_with(at: u32, answer: &'static str) -> Vec<(u32, Event)> {
    match answer {
        "Save" => press(at, Key::Enter),
        "Escape" => press(at, Key::Escape),
        _ => left(at, on(answer)),
    }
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
    let [x, y] = on("a.toml");
    events.extend(click(70, x, y, MouseButton::Middle));
    play(&mut project, "open", 80, events, |_, frame, editor| {
        if [39, 49, 59, 69].contains(&frame) {
            // Ctrl+W leaves the other file in front.
            assert_eq!(has(editor, "Save"), frame != 49, "{frame}");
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
        ("save", "Save", false, NEW),
        ("dont-save", "Don't save", false, OLD),
        ("cancel", "Cancel", true, OLD),
        ("escape", "Escape", true, OLD),
    ] {
        let mut project = project(&format!("tabs-close-{name}"));
        let mut events = both();
        events.extend(write_all(40, "name = \"new\""));
        events.extend(left(50, on("Close a.toml")));
        events.extend(answer_with(62, answer));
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
        events.extend(answer_with(55, answer));
        let mut last = 0;
        play(&mut project, name, 70, events, |_, frame, _| last = frame);
        assert_eq!(last < 60, is_over, "{name}");
        assert_eq!(read(&project, A), expected, "{name}");
    }
}

#[test]
fn the_window_knows_whether_something_is_not_saved() {
    let mut project = project("tabs-unsaved");
    let mut events = both();
    events.extend(write_all(40, "name = \"new\""));
    events.extend([(50, Event::Shortcut('S'))]);
    let mut said = Vec::new();
    play(&mut project, "unsaved", 60, events, |project, frame, _| {
        if [39, 49, 59].contains(&frame) {
            said.push(project.is_unsaved);
        }
    });
    assert_eq!(said, [false, true, false]);
    assert_eq!(read(&project, A), NEW);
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
        events.extend(answer_with(72, answer));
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
    events.extend(left(13, on("Entities")));
    events.extend(left(17, on("door hall")));
    events.extend(left(21, on("Buttons")));
    events.extend(left(25, on("Open texts/a.toml")));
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

#[test]
fn an_entity_of_a_file_is_shown_in_the_map() {
    let mut project = project("tabs-entity");
    let mut events = menu(2, "View", "Buttons");
    events.extend(left(12, on("Open settings.toml")));
    // A list does not take the file away.
    events.extend(left(16, on("Entities")));
    events.extend(left(20, on("light 1")));
    events.extend(left(30, on("The door")));
    let mut eyes = Vec::new();
    play(&mut project, "entity", 45, events, |_, frame, editor| {
        eyes.push(editor.eye());
        match frame {
            28 => assert!(has(editor, "The door")),
            44 => assert!(!has(editor, "The door") && has(editor, "door hall")),
            _ => {}
        }
    });
    assert_eq!(eyes[10], eyes[28]);
    assert_ne!(eyes[28], eyes[44]);
}

#[test]
fn many_tabs_scroll_and_are_in_a_list() {
    let mut project = project("tabs-many");
    let names = (0..14).map(|i| format!("texts/language-{i}.toml"));
    for file in names.chain(["controls/a.toml".into()]) {
        let text = if file.starts_with("texts") {
            "name = \"x\""
        } else {
            ""
        };
        let input = json!({ "folder": "game", "file": file, "lines": [text] });
        project.run("write-file", input);
    }
    // Only the last layout can name them all without a click for each.
    play(
        &mut project,
        "first",
        25,
        menu(2, "View", "Buttons"),
        |_, _, _| {},
    );
    let layout = project.workspace.join("game/.isotope/window-layout.toml");
    let text = fs::read_to_string(&layout).unwrap();
    let names = (0..14).map(|i| format!("\"texts/language-{i}.toml\", "));
    let names: String = names.collect();
    let all = format!("open_files = [{names}\"controls/a.toml\", \"{A}\"]");
    fs::write(&layout, text.replace("open_files = []", &all)).unwrap();
    let mut events = left(5, on("Open files"));
    events.extend(left(12, on("texts/a.toml")));
    events.extend(write_all(25, "name = \"new\""));
    play(&mut project, "many", 42, events, |_, frame, editor| {
        if frame == 41 {
            assert!(has(editor, "Close texts/a.toml"));
            let [_, y] = editor.place_of("3D view").unwrap();
            assert!((y - TOP - 12.0).abs() < 2.0, "{y}");
        }
    });
}

#[test]
fn another_command_says_what_it_does_before_it_runs() {
    let mut project = project("tabs-command");
    let mut events = menu(2, "View", "Buttons");
    events.extend(left(12, on("Forget")));
    events.extend(left(22, on("Run")));
    play(&mut project, "command", 35, events, |_, frame, editor| {
        let has_run = has(editor, "Result of forget-all");
        match frame {
            20 => assert!(has(editor, "Run forget-all?") && !has_run),
            34 => assert!(has_run && !has(editor, "Run forget-all?")),
            _ => {}
        }
    });
}

#[test]
fn undo_never_brings_back_the_text_of_another_project() {
    let mut project = project("tabs-undo");
    let other = json!({ "folder": "other", "author": "Ada" });
    project.run("create-project", other);
    let theirs = json!({ "folder": "other", "file": A, "lines": ["name = \"other\""] });
    project.run("write-file", theirs);
    let mut events = both();
    events.extend(write_all(40, "name = \"new\""));
    events.extend(menu(50, "File", "Open project"));
    events.extend(left(62, on("other")));
    events.extend(left(72, on("Don't save")));
    events.extend(menu(85, "View", "Buttons"));
    events.extend(left(97, on("Open texts/a.toml")));
    events.extend(click(110, 500.0, 185.0, MouseButton::Left));
    events.extend(shortcut(115, 'Z'));
    events.extend(shortcut(120, 'S'));
    play(
        &mut project,
        "tabs-undo",
        130,
        events,
        |_, frame, editor| {
            assert!(frame != 112 || has(editor, "name = \"other\"\n"));
        },
    );
    let text = fs::read_to_string(project.workspace.join("other").join(A)).unwrap();
    assert_eq!(text, "name = \"other\"\n");
}

#[test]
fn a_file_with_unsaved_text_is_not_replaced_by_a_new_name() {
    let mut project = project("tabs-replace");
    project.write_file("texts/c.toml", OLD);
    play(
        &mut project,
        "",
        25,
        menu(2, "View", "Buttons"),
        |_, _, _| {},
    );
    let layout = project.workspace.join("game/.isotope/window-layout.toml");
    let text = fs::read_to_string(&layout).unwrap();
    let open = format!("open_files = [\"{A}\", \"texts/c.toml\"]");
    fs::write(&layout, text.replace("open_files = []", &open)).unwrap();
    let mut events = left(5, on("c.toml"));
    events.extend(write_all(15, "name = \"mine\""));
    events.extend(left(25, on("a.toml")));
    events.extend(left(40, on("Rename")));
    events.extend(left(50, on("c.toml")));
    let at = |project: &mut Project, frame, editor: &mut Editor| match frame {
        30 => fs::remove_file(project.workspace.join("game/texts/c.toml")).unwrap(),
        48 => assert!(editor.refused().unwrap().contains("not saved")),
        59 => assert!(has(editor, "name = \"mine\"")),
        _ => {}
    };
    play(&mut project, "tabs-replace", 60, events, at);
    assert_eq!(read(&project, A), OLD);
}

#[test]
fn what_is_typed_right_before_closing_counts() {
    let mut project = project("tabs-typed");
    let mut events = both();
    events.extend(click(40, 500.0, 185.0, MouseButton::Left));
    events.extend([(50, Event::Typed('x')), (50, Event::CloseRequested)]);
    play(
        &mut project,
        "tabs-typed",
        60,
        events,
        |_, frame, editor| {
            assert!(frame != 59 || has(editor, "Don't save"));
        },
    );
}

#[test]
fn buttons_for_the_map_wait_until_it_can_be_seen() {
    let mut project = project("tabs-buttons");
    project.add("box min 3 3 0  max 4 4 1  texture crate");
    let map = project.map();
    let mut events = both();
    events.extend(left(40, on("Undo")));
    play(&mut project, "tabs-buttons", 55, events, |_, _, _| {});
    assert_eq!(project.map(), map);
    // The files are still open from before, and the panel too.
    let mut events = left(10, on("Select"));
    events.extend(left(15, on("Entities")));
    events.extend(left(20, on("door hall")));
    events.extend(left(30, on("a.toml")));
    play(
        &mut project,
        "tabs-options",
        45,
        events,
        |_, frame, editor| {
            assert!(frame != 28 || has(editor, "Copy"));
            assert!(frame != 44 || has(editor, "Choose the tab 3D view to use the tool."));
        },
    );
}
