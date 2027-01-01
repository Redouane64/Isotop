// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which scripts belong to a map, and those of packages, for agents and in the window.

mod editor;

use commands::{Call, Error};
use editor::{Project, left, menu, on, open_file, picture, press, save, show_files};
use editor_api::{Open, Panel, Panels, Request, egui};
use platform_api::{Event, Key};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

const LAMP: &str = "entity_type('lantern', 'Shines')
icon('lightbulb')
property('power', 60, 'How bright it is')
range('power', 0, 100)
unit('power', 'W', 5)
property('mood', 'warm', 'Its light')
choices('mood', 'warm cold', { 'As a candle', 'As the moon' })
property('tint', vector.create(255, 255, 255), 'Its color')
means('tint', 'color')
links('target', 'What it starts')
state('uses', 0, 'How often')
share('uses')
share('mood')
";
const VIEW: &str = "function draw() end\n";

fn write(project: &Project, file: &str, text: &str) {
    let path = project.workspace.join("game").join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Puts a package with these files into the game.
fn install(project: &mut Project, files: &[(&str, &str)]) {
    project.run(
        "create-project",
        json!({ "folder": "props", "name": "props", "author": "Ada" }),
    );
    for (file, text) in files {
        let path = project.workspace.join("props").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    for (command, folder, other) in [
        ("build-package", "props", "output"),
        ("install-package", "game", "package"),
    ] {
        project.run(command, json!({ "folder": folder, other: "props.package" }));
    }
}

fn refused(project: &mut Project, command: &str, input: Value) -> Error {
    let call = Call {
        command,
        input,
        confirmed: true,
    };
    project
        .commands
        .run(&mut project.context, call)
        .unwrap_err()
}

#[test]
fn a_type_says_its_script_and_what_its_properties_allow() {
    let mut project = Project::new("scripts-types");
    install(&mut project, &[("scripts/light.luau", LAMP)]);
    let own = LAMP.replace("'lantern'", "'torch'");
    write(&project, "scripts/fire.luau", &own);
    let list = project.run("list-entity-types", json!({ "folder": "game" }));
    let types = list["types"].as_array().unwrap();
    let find = |name: &str| types.iter().find(|t| t["name"] == name).unwrap();
    assert_eq!(
        *find("lantern"),
        json!({
            "name": "lantern", "description": "Shines", "needs_shapes": false,
            "can_be_activated": false, "icon": "lightbulb",
            "script": "scripts/light.luau", "package": "props",
            "properties": [
                {
                    "name": "power", "description": "How bright it is", "kind": "number",
                    "default": "60", "min": 0.0, "max": 100.0, "unit": "W", "step": 5.0,
                },
                {
                    "name": "mood", "description": "Its light", "kind": "text",
                    "default": "warm", "choices": [
                        { "name": "warm", "description": "As a candle" },
                        { "name": "cold", "description": "As the moon" },
                    ],
                },
                {
                    "name": "tint", "description": "Its color", "kind": "vector",
                    "default": "255 255 255", "meaning": "color",
                },
                {
                    "name": "target", "description": "What it starts",
                    "kind": "names of entities, separated by spaces", "default": "",
                    "is_links": true,
                },
            ],
            "shared": ["mood", "uses"],
        })
    );
    let torch = find("torch");
    assert_eq!(torch["script"], "scripts/fire.luau");
    // Nothing is said about a package or a script that isn't there.
    assert_eq!(torch.get("package"), None);
    assert_eq!(find("door").get("script"), None);
    assert_eq!(find("door").get("shared"), None);
}

#[test]
fn a_map_has_a_list_of_its_scripts() {
    let mut project = Project::new("scripts-list");
    install(
        &mut project,
        &[
            ("scripts/light.luau", LAMP),
            ("scripts/bell.luau", "entity_type('bell', 'Theirs')"),
        ],
    );
    write(
        &project,
        "scripts/pillar.luau",
        "entity_type('pillar', 'Sinks')",
    );
    write(&project, "scripts/ring.luau", "entity_type('bell', 'Ours')");
    write(&project, "scripts/broken.luau", "\nentity_type(");
    write(&project, "view-scripts/speed.luau", VIEW);
    write(&project, "view-scripts/map.luau", VIEW);
    let settings = project.workspace.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let chosen = "\n[maps.\"maps/test.map\"]\nview_scripts = [\"speed\"]\n";
    fs::write(&settings, text + chosen).unwrap();
    // On the lines 9 and later.
    project.add("entity pillar  name left");
    project.add("entity lantern");
    project.add("entity pillar");

    let start = project.run("list-scripts", json!({ "folder": "game" }));
    assert_eq!(start["map"], "game/maps/test.map");
    let script = |file: &str| json!({ "file": file });
    let theirs = |file: &str| json!({ "file": file, "package": "props" });
    assert_eq!(
        start["scripts"],
        json!([
            {
                "file": "scripts/light.luau", "package": "props", "type": "lantern",
                "description": "Shines", "count": 1, "entities": [{ "line": 10 }],
            },
            {
                "file": "scripts/pillar.luau", "type": "pillar", "description": "Sinks",
                "count": 2, "entities": [{ "name": "left", "line": 9 }, { "line": 11 }],
            },
        ])
    );
    assert_eq!(
        start["view_scripts"],
        json!([script("view-scripts/speed.luau")])
    );
    assert_eq!(
        start["unused"],
        json!([
            theirs("scripts/bell.luau"),
            script("scripts/ring.luau"),
            script("view-scripts/map.luau"),
        ])
    );
    let mistakes = start["mistakes"].as_array().unwrap();
    assert_eq!(mistakes.len(), 1, "{mistakes:?}");
    assert_eq!(mistakes[0]["file"], "scripts/broken.luau");
    assert!(mistakes[0]["line"].is_number(), "{mistakes:?}");

    // Another map chooses nothing, so every view script runs.
    let other = json!({ "folder": "game", "map": "maps/start.map" });
    let other = project.run("list-scripts", other);
    assert_eq!(other["scripts"], json!([]));
    assert_eq!(other["view_scripts"].as_array().unwrap().len(), 2);
    let gone = json!({ "folder": "game", "map": "maps/gone.map" });
    let error = refused(&mut project, "list-scripts", gone);
    assert!(error.to_string().contains("game/maps/gone.map"), "{error}");
}

#[test]
fn many_entities_are_counted_and_not_all_listed() {
    let mut project = Project::new("scripts-many");
    write(
        &project,
        "scripts/pillar.luau",
        "entity_type('pillar', 'Sinks')",
    );
    let map = project.map() + &"entity pillar\n".repeat(60);
    project.write_map(&map);
    let list = project.run("list-scripts", json!({ "folder": "game" }));
    let script = &list["scripts"][0];
    assert_eq!(script["count"], 60);
    assert_eq!(script["entities"].as_array().unwrap().len(), 50);
}

#[test]
fn a_file_of_a_package_can_be_read_and_not_changed() {
    let mut project = Project::new("scripts-package");
    install(
        &mut project,
        &[
            ("scripts/light.luau", LAMP),
            ("view-scripts/speed.luau", VIEW),
        ],
    );
    let list = project.run("list-files", json!({ "folder": "game" }));
    let light = json!({ "file": "scripts/light.luau", "package": "props" });
    let files = list["files"].as_array().unwrap();
    assert!(files.contains(&light), "{files:?}");

    let file = |file: &str| json!({ "folder": "game", "file": file });
    let read = project.run("read-file", file("scripts/light.luau"));
    assert_eq!(read["package"], "props");
    assert_eq!(read["lines"][0]["text"], "entity_type('lantern', 'Shines')");
    let view = project.run("read-file", file("view-scripts/speed.luau"));
    assert_eq!(view["package"], "props");

    let mut change = file("scripts/light.luau");
    change["revision"] = read["revision"].clone();
    let mut edit = change.clone();
    edit["edits"] = json!([{ "line": 1, "remove": 1 }]);
    let mut replace = change.clone();
    replace["lines"] = json!(["-- Mine"]);
    let package = project.workspace.join("game/packages/props.package");
    let before = fs::read(&package).unwrap();
    for (command, input) in [
        ("edit-file", edit),
        ("write-file", replace),
        ("delete-file", change),
        ("undo-file", file("scripts/light.luau")),
    ] {
        let error = refused(&mut project, command, input);
        let Error::Failed { message, fix, .. } = error else {
            panic!("{command}: {error}");
        };
        assert_eq!(message, "belongs to the package \"props\"", "{command}");
        let fix = fix.unwrap();
        assert!(fix.contains("a script with the same type"), "{fix}");
    }
    assert_eq!(fs::read(&package).unwrap(), before);
    assert!(!project.workspace.join("game/scripts/light.luau").exists());

    // What the message says to do.
    let mut own = file("scripts/mine.luau");
    own["lines"] = json!(["entity_type('lantern', 'Mine')"]);
    project.run("write-file", own);
    let list = project.run("list-entity-types", json!({ "folder": "game" }));
    let mut types = list["types"].as_array().unwrap().iter();
    let lamp = types.find(|t| t["name"] == "lantern").unwrap();
    assert_eq!(lamp["script"], "scripts/mine.luau");
    let gone = refused(&mut project, "read-file", file("scripts/gone.luau"));
    assert!(
        gone.to_string().contains("game/scripts/gone.luau"),
        "{gone}"
    );
}

#[test]
fn the_window_shows_a_script_of_a_package_for_reading() {
    let mut project = Project::new("scripts-panel");
    let wide = "very ".repeat(60);
    let script = format!("entity_type('lantern', 'Shines')\n-- {wide}wide");
    install(&mut project, &[("scripts/light.luau", &script)]);
    let shown: &str = (script + "\n").leak();
    let mut events = show_files(5);
    events.extend(left(20, on("packages")));
    events.extend(left(30, on("packages/props")));
    events.extend(open_file(40, "scripts/light.luau"));
    events.extend(left(55, [600.0, 400.0]));
    events.push((
        58,
        Event::Scrolled {
            dx: -200.0,
            dy: 0.0,
        },
    ));
    events.extend("no".chars().map(|c| (60, Event::Typed(c))));
    events.extend(press(62, Key::Backspace));
    project.open(80, events, |_, frame, editor| {
        if frame < 79 {
            return;
        }
        if let Ok(folder) = std::env::var("PICTURES") {
            save(&picture(editor), &format!("{folder}/package.png"));
        }
        let has = |text: &str| editor.place_of(text).is_ok();
        assert!(has(shown) && !has("Save"));
        let why = "From the package props, so it can't be changed. To replace it, make a script \
                   here that defines the same type.";
        assert!(has(why));
    });
    assert!(
        !project
            .workspace
            .join("game/scripts")
            .join("light.luau")
            .exists()
    );
}

/// Notes which file defines the type `pillar`, and its description.
struct Watcher(Rc<RefCell<Option<[String; 2]>>>);

impl Panel for Watcher {
    fn name(&self) -> &str {
        "Watcher"
    }

    fn draw(&mut self, _: &mut egui::Ui, open: &Open, _: &mut Vec<Request>) {
        let found = open.entity_types.get("pillar");
        *self.0.borrow_mut() =
            found.map(|pillar| [pillar.script().unwrap().into(), pillar.description().into()]);
    }
}

#[test]
fn an_open_window_follows_the_scripts() {
    let mut project = Project::new("scripts-follow");
    write(&project, "scripts/a.luau", "entity_type('pillar', 'Sinks')");
    let seen = Rc::new(RefCell::new(None));
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let watcher = Watcher(seen.clone());
    registry.slot::<Panels>().0.push(Box::new(watcher));
    let folder = project.workspace.join("game/scripts");
    let is_seen = |file: &str, description: &str| {
        let wanted = [file, description].map(String::from);
        assert_eq!(*seen.borrow(), Some(wanted));
    };
    project.open_in(
        registry,
        Some("game"),
        90,
        menu(5, "View", "Watcher"),
        |_, frame, _| match frame {
            20 => {
                is_seen("scripts/a.luau", "Sinks");
                fs::rename(folder.join("a.luau"), folder.join("b.luau")).unwrap();
            }
            40 => {
                is_seen("scripts/b.luau", "Sinks");
                fs::write(folder.join("b.luau"), "entity_type('pillar', 'Rises')").unwrap();
            }
            60 => {
                is_seen("scripts/b.luau", "Rises");
                fs::write(folder.join("b.luau"), "entity_type('column', 'Rises')").unwrap();
            }
            89 => assert_eq!(*seen.borrow(), None),
            _ => {}
        },
    );
}

#[test]
fn definitions_for_code_editors_replace_older_ones() {
    let mut project = Project::new("definitions");
    let input = json!({ "folder": "game" });
    let written = project.run("write-definitions", input.clone());
    let file = written["files"][0].as_str().unwrap().to_string();
    let path = project.workspace.join(&file);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("entity_type"), "{text}");
    fs::write(&path, "old").unwrap();
    project.run("write-definitions", input);
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

/// What a command warns about in scripts: files, lines, messages and fixes.
fn about_scripts(project: &mut Project, command: &str) -> Vec<Value> {
    let result = project.run(command, json!({ "folder": "game" }));
    let warnings = result["warnings"].as_array().unwrap().clone();
    let is_script = |warning: &Value| warning["file"].as_str().unwrap().contains("scripts/");
    warnings.into_iter().filter(is_script).collect()
}

#[test]
fn wrong_names_in_scripts_are_found_without_running_them() {
    let mut project = Project::new("script-names");
    let chest = "entity_type('chest', 'Opens')
property('found', 0, 'How many')
share('found')
local function helper() return get end
function used(self)
	set(self, 'found', get(self, 'found') + 1)
	if get(self, 'use') and get(self, 'timer') then helper() end
	print(math.floor(1))
end
function timer(self) end
";
    let hud = "function draw() local n = shared_value('vault', 'found') end\n";
    write(&project, "scripts/chest.luau", chest);
    write(&project, "view-scripts/hud.luau", hud);
    project.add("entity chest  name vault");
    for command in ["compile-map", "check-project"] {
        assert_eq!(about_scripts(&mut project, command), [] as [Value; 0]);
    }

    let wrong = format!(
        "{chest}function activated(self)
	show_mesage(get(self, 'fuond'))
	draw_text('top', 'Open')
end
"
    );
    write(&project, "scripts/chest.luau", &wrong);
    write(
        &project,
        "view-scripts/hud.luau",
        &hud.replace("found", "fuond"),
    );
    // One that can't be loaded has only that mistake.
    write(
        &project,
        "item-scripts/torch.luau",
        "function step() sparkle() end\nerror('no')\n",
    );
    install(
        &mut project,
        &[("view-scripts/theirs.luau", "function draw() sparkle() end")],
    );
    for (command, folder) in [("compile-map", "game/"), ("check-project", "")] {
        let found = about_scripts(&mut project, command);
        let about = |file: &str| {
            let file = format!("{folder}{file}");
            let found = found.iter().filter(|warning| warning["file"] == file);
            let found =
                found.map(|w| (w["line"].as_u64(), w["message"].as_str(), w["fix"].as_str()));
            found.collect::<Vec<_>>()
        };
        let elsewhere = "only scripts in view-scripts have a function \"draw_text\", and not \
                         those in scripts";
        assert_eq!(
            about("scripts/chest.luau"),
            [
                (
                    Some(12),
                    Some("there is no function \"show_mesage\""),
                    Some("write show_message")
                ),
                (
                    Some(12),
                    Some("\"chest\" has no property \"fuond\""),
                    Some("write \"found\"")
                ),
                (Some(13), Some(elsewhere), None),
            ]
        );
        assert_eq!(
            about("view-scripts/hud.luau"),
            [(
                Some(1),
                Some("no type of entity shares \"fuond\""),
                Some("write \"found\"")
            )]
        );
        assert_eq!(about("item-scripts/torch.luau").len(), 1);
        assert_eq!(found.len(), 5, "{found:?}");
    }
}
