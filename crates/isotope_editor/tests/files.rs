// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Menus, settings and other texts of a project, made and changed as a coding agent
//! would.

mod agent;

use std::fs;
use std::path::PathBuf;

use agent::Agent;
use serde_json::{Value, json};

struct Game(Agent);

impl Game {
    fn new(test: &str) -> Self {
        let agent = Agent::new(test);
        agent.create_game();
        Self(agent)
    }

    fn path(&self, file: &str) -> PathBuf {
        self.0.0.join("game").join(file)
    }

    fn call(&self, command: &str, input: Value) -> (i32, Value) {
        let mut input = input;
        input["folder"] = json!("game");
        let mut args = vec![command, "--input"];
        let input = input.to_string();
        args.push(&input);
        if command == "delete-file" {
            args.push("--confirm");
        }
        self.0.json(&args)
    }

    fn done(&self, command: &str, input: Value) -> Value {
        let (code, value) = self.call(command, input);
        assert_eq!(code, 0, "{command}: {value}");
        value
    }

    fn refused(&self, command: &str, input: Value) -> Value {
        let (code, value) = self.call(command, input.clone());
        assert_ne!(code, 0, "{command}: {input}");
        value
    }

    fn write(&self, file: &str, text: &str) -> Value {
        self.done("write-file", text_input(file, text))
    }
}

fn text_input(file: &str, text: &str) -> Value {
    json!({ "file": file, "lines": text.lines().collect::<Vec<_>>() })
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

const MENU: &str = "[background]
color = '#ff0000'
[[panels]]
[[panels.parts]]
kind = 'button'
text = 'Play'
does = 'play'
[[panels.parts]]
kind = 'button'
text = 'Load'
does = 'open load'
";

#[test]
fn an_agent_makes_a_menu_and_looks_at_it() {
    let game = Game::new("menu");
    let main = "menus/main.toml";

    // The other menu can come later.
    let made = game.write(main, MENU);
    let warning = &made["warnings"][0];
    assert_eq!(text(warning, "file"), "game/menus/main.toml");
    assert_eq!(warning["line"], 8);
    assert!(text(warning, "message").contains("menus/load.toml"));
    let load = "[[panels]]\nparts = [{ kind = 'saves', does = 'load', empty = 'None' }]";
    assert_eq!(game.write("menus/load.toml", load)["warnings"], json!([]));
    let listed = game.done("list-files", json!({}));
    let expected = ["isotope.toml", "menus/load.toml", main];
    let expected = expected.map(|file| json!({ "file": file, "package": null }));
    assert_eq!(listed["files"], json!(expected));

    // A mistake in a change, with its line, and the same change without it.
    let edit = |revision: &Value, line: &str| {
        json!({
            "file": main,
            "revision": revision,
            "edits": [{ "line": 6, "remove": 1, "insert": [line] }],
        })
    };
    let error = game.refused("edit-file", edit(&made["revision"], "txet = 'New'"));
    assert_eq!(text(&error, "file"), "game/menus/main.toml");
    assert!(error["line"].is_number(), "{error}");
    assert!(text(&error, "message").contains("txet"), "{error}");
    let written = fs::read_to_string(game.path(main)).unwrap();
    assert_eq!(written, MENU);
    let new = edit(&made["revision"], "text = 'New game'");
    let changed = game.done("edit-file", new.clone());
    assert_eq!(
        (&changed["can_undo"], &changed["warnings"]),
        (&json!(1), &json!([]))
    );
    let wanted = json!({ "file": main, "contains": "New" });
    let read = game.done("read-file", wanted);
    assert_eq!(read["revision"], changed["revision"]);
    assert_eq!(
        read["lines"],
        json!([{ "line": 6, "text": "text = 'New game'" }])
    );

    // The numbers of an old version.
    let error = game.refused("edit-file", new);
    assert!(text(&error, "fix").contains("read-file"), "{error}");

    let shot = |menu: &str, output: &str, more: Value| {
        let mut input = json!({ "menu": menu, "output": output, "renderer": "soft" });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        input
    };
    let picture = |name: &str| picture(&game.0.0.join(name));
    game.done("screenshot-menu", shot("main", "game/a.png", json!({})));
    let more = json!({ "focus": 2, "size": [640, 400] });
    game.done(
        "screenshot-menu",
        shot("main", "game/b.png", json!({ "focus": 2 })),
    );
    game.done("screenshot-menu", shot("main", "game/c.png", more));
    let (first, second) = (picture("game/a.png"), picture("game/b.png"));
    assert_eq!((first.0, first.1), (1280, 720));
    assert_eq!(first.2[..3], [255, 0, 0]);
    assert!(first.2 != second.2, "the focus did not move");
    let small = picture("game/c.png");
    assert_eq!((small.0, small.1), (640, 400));
    let error = game.refused(
        "screenshot-menu",
        shot("main", "game/d.png", json!({ "focus": 3 })),
    );
    assert!(error.to_string().contains("at most 2"), "{error}");
    // Never over another file, and only what there is.
    game.refused("screenshot-menu", shot("main", "game/a.png", json!({})));
    let error = game.refused("screenshot-menu", shot("mian", "game/d.png", json!({})));
    assert!(error.to_string().contains("load, main"), "{error}");
    game.done("screenshot-menu", shot("load", "game/d.png", json!({})));

    let undone = game.done("undo-file", json!({ "file": main }));
    assert_eq!(undone["revision"], made["revision"]);
    assert_eq!(fs::read_to_string(game.path(main)).unwrap(), MENU);
    game.refused("undo-file", json!({ "file": main }));
    let redone = game.done("redo-file", json!({ "file": main }));
    assert_eq!(redone["revision"], changed["revision"]);
}

const START: &str = "
[[panels]]
parts = [
    { kind = 'button', text = 'Play', does = 'play' },
    { kind = 'button', text = 'Cellar', does = 'play maps/cellar.map' },
    { kind = 'button', text = 'Options', does = 'open options' },
    { kind = 'button', text = 'Go on', does = 'close', when = 'playing' },
    { kind = 'button', text = 'Keep', does = 'keep settings', enabled_when = 'trying settings' },
    { kind = 'button', text = 'Quit', does = 'quit', asks = 'Sure?', yes = 'Yes', no = 'No' },
]";
const PAUSE: &str = "
[[panels]]
parts = [
    { kind = 'button', text = 'Go on', does = 'close' },
    { kind = 'button', text = 'Save', does = ['save quick', 'open options'] },
    { kind = 'button', text = 'Leave', does = ['leave', 'open main'], asks = 'Sure?', yes = 'Leave', no = 'Stay' },
]";
const OPTIONS: &str = "
[[panels]]
parts = [
    { kind = 'saves', does = 'load' },
    { kind = 'button', text = 'Back', does = 'back' },
]";

/// A project whose `main` is open at first, and `pause` while playing.
fn game_with_menus(test: &str) -> Game {
    let game = Game::new(test);
    for (name, text) in [("main", START), ("pause", PAUSE), ("options", OPTIONS)] {
        game.write(&format!("menus/{name}.toml"), text);
    }
    let file = game.path("isotope.toml");
    let settings = fs::read_to_string(&file).unwrap();
    let settings = format!("start_menu = 'main'\n{settings}\n[play]\npause_menu = 'pause'\n");
    fs::write(file, settings).unwrap();
    game
}

#[test]
fn an_agent_presses_the_buttons_of_menus() {
    let game = game_with_menus("press");
    let example = ["Example 1", "Example 2", "Example 3", "Back"];
    let main = ["Play", "Cellar", "Options", "Quit"];
    let pause = ["Go on", "Save", "Leave"];
    let none: &[&str] = &[];
    let screen = |playing: bool, menus: &[&str], buttons: &[&str]| json!({ "playing": playing, "menus": menus, "buttons": buttons });
    let steps = [
        (
            "Options",
            json!(["open options"]),
            screen(false, &["main", "options"], &example),
        ),
        ("Back", json!(["back"]), screen(false, &["main"], &main)),
        ("Quit", json!([]), screen(false, &["main"], &["Yes", "No"])),
        ("Escape", json!([]), screen(false, &["main"], &main)),
        // The first menu stays.
        ("Escape", json!(["back"]), screen(false, &["main"], &main)),
        ("Play", json!(["play"]), screen(true, none, none)),
        (
            "Escape",
            json!(["open pause"]),
            screen(true, &["pause"], &pause),
        ),
        (
            "Save",
            json!(["save quick", "open options"]),
            screen(true, &["pause", "options"], &example),
        ),
        (
            "Example 2",
            json!(["load example-2"]),
            screen(true, none, none),
        ),
        (
            "Escape",
            json!(["open pause"]),
            screen(true, &["pause"], &pause),
        ),
        ("Go on", json!(["close"]), screen(true, none, none)),
        (
            "Escape",
            json!(["open pause"]),
            screen(true, &["pause"], &pause),
        ),
        (
            "Leave",
            json!([]),
            screen(true, &["pause"], &["Leave", "Stay"]),
        ),
        (
            "Leave",
            json!(["leave", "open main"]),
            screen(false, &["main"], &main),
        ),
        ("Quit", json!([]), screen(false, &["main"], &["Yes", "No"])),
        ("Yes", json!(["quit"]), screen(false, none, none)),
    ];
    let press: Vec<_> = steps.iter().map(|(button, ..)| *button).collect();
    let tried = game.done("try-menu", json!({ "press": press }));
    assert_eq!(tried["first"], screen(false, &["main"], &main));
    let pressed = tried["pressed"].as_array().unwrap();
    assert_eq!(pressed.len(), steps.len());
    for ((button, requests, then), pressed) in steps.iter().zip(pressed) {
        assert_eq!(pressed["button"], *button);
        assert_eq!(pressed["requests"], *requests, "{button}");
        assert_eq!(pressed["then"], *then, "{button}");
        let starts = (*button == "Play").then_some("maps/start.map");
        assert_eq!(pressed["starts"], json!(starts), "{button}");
    }

    // It can begin anywhere.
    let tried = game.done("try-menu", json!({ "menu": "pause" }));
    assert_eq!(tried["first"], screen(true, &["pause"], &pause));
    let options = json!({ "menu": "options", "press": ["Back"] });
    let tried = game.done("try-menu", options);
    assert_eq!(tried["pressed"][0]["then"], screen(false, &["main"], &main));
}

#[test]
fn a_button_that_cannot_work_is_an_error() {
    let game = game_with_menus("press-wrong");
    let error = |press: Value| {
        game.refused("try-menu", json!({ "press": press }))
            .to_string()
    };
    let missing = error(json!(["Options", "Back", "Cellar"]));
    assert!(missing.contains("game/maps/cellar.map"), "{missing}");
    fs::write(game.path("maps/cellar.map"), "isotope-map 1\nnonsense").unwrap();
    let broken = error(json!(["Cellar"]));
    assert!(
        broken.contains("nonsense") && broken.contains("\"line\":2"),
        "{broken}"
    );

    let unknown = error(json!(["Options", "Plya"]));
    assert!(
        unknown.contains("press[1]") && unknown.contains("Example 3"),
        "{unknown}"
    );
    assert!(error(json!(["Keep"])).contains("gray"));
    // Only there while playing.
    assert!(!error(json!(["Go on"])).contains("gray"));
    assert!(error(json!(["Play", "Play"])).contains("without a menu"));
    assert!(error(json!(["Quit", "Yes", "Escape"])).contains("nothing more"));
    assert!(error(json!(vec!["Options"; 101])).contains("at most 100"));
    let none = game.refused("try-menu", json!({ "menu": "mian" }));
    assert!(none.to_string().contains("main, options, pause"), "{none}");
    let bare = Game::new("press-bare").refused("try-menu", json!({}));
    assert!(bare.to_string().contains("start_menu"), "{bare}");
}

/// Its size and pixels.
fn picture(file: &std::path::Path) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(fs::File::open(file).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    (info.width, info.height, pixels)
}

#[test]
fn every_kind_of_file_is_read_as_the_game_reads_it() {
    let game = Game::new("kinds");
    let material = "texture = 'bricks'";
    for (file, good, bad, line) in [
        (
            "menus/a.toml",
            "[[panels]]\nparts = []",
            "[[panels]]\nsize = 3",
            2,
        ),
        (
            "controls/a.toml",
            "[wave]\nkeys = ['G']",
            "[wave]\nkeys = ['Gee']",
            2,
        ),
        (
            "settings.toml",
            "[blood]\nusual = true",
            "\n[blood]\nusual = []",
            3,
        ),
        (
            "texts/german.toml",
            "name = 'Deutsch'\n[texts]\n\"Play\" = 'Spielen'",
            "name = 'Deutsch'\ntexts = 3",
            2,
        ),
        ("materials/a.toml", material, "texture = 3", 1),
        (
            "scripts/a.luau",
            "entity_type(\"beacon\", \"Blinks\")",
            "\nentity_type(3)",
            2,
        ),
        (
            "item-scripts/a.luau",
            "state(\"on\", 0)\nfunction step(now) end",
            "\nstate(\"On\", 0)\nfunction step(now) end",
            2,
        ),
        (
            "view-scripts/a.luau",
            "function draw() end",
            "\nfunction draw() local 3 end",
            2,
        ),
    ] {
        let error = game.refused("write-file", text_input(file, bad));
        assert_eq!(text(&error, "file"), format!("game/{file}"), "{error}");
        assert_eq!(error["line"], line, "{error}");
        assert!(!game.path(file).exists(), "{file}");
        game.write(file, good);
        let written = fs::read_to_string(game.path(file)).unwrap();
        assert_eq!(written, good.lines().collect::<Vec<_>>().join("\n") + "\n");
    }
    // The picture of a material can come later.
    let made = game.write("materials/b.toml", "texture = 'gone'");
    assert_eq!(text(&made["warnings"][0], "file"), "game/materials/b.toml");
    assert!(
        text(&made["warnings"][0], "message").contains("textures/gone.png"),
        "{made}"
    );
    assert_eq!(
        game.write("materials/c.toml", material)["warnings"],
        json!([])
    );
    // Nothing can name these.
    game.refused("write-file", text_input("menus/A b.toml", MENU));
    game.refused("write-file", text_input("scripts/a.py", "print(1)"));
    let item = "function step(now) end";
    game.refused("write-file", text_input("item-scripts/A.luau", item));
    // Two scripts define the same, which the second one can't know.
    let same = game.write("scripts/b.luau", "entity_type(\"beacon\", \"Blinks\")");
    assert!(
        same["warnings"].to_string().contains("scripts/a.luau"),
        "{same}"
    );
}

#[test]
fn a_change_tells_what_it_breaks_elsewhere() {
    let game = Game::new("elsewhere");
    let settings = "[blood]\nusual = true";
    let made = game.write("settings.toml", settings);
    let menu = "[[panels]]\nparts = [{ kind = 'setting', text = 'Blood', setting = 'blood' }]";
    assert_eq!(game.write("menus/main.toml", menu)["warnings"], json!([]));

    let mut other = text_input("settings.toml", "[gore]\nusual = true");
    other["revision"] = made["revision"].clone();
    let changed = game.done("write-file", other);
    let warnings = changed["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{changed}");
    assert_eq!(text(&warnings[0], "file"), "game/menus/main.toml");
    let which = json!({ "file": "settings.toml" });
    assert_eq!(game.done("undo-file", which.clone())["warnings"], json!([]));

    // A deleted file comes back.
    let delete = json!({ "file": "settings.toml", "revision": made["revision"] });
    let args = [
        "delete-file",
        "--folder",
        "game",
        "--file",
        "settings.toml",
        "--revision",
    ];
    let args = [&args[..], &[text(&made, "revision")]].concat();
    let (code, asked) = game.0.json(&args);
    assert_eq!((code, text(&asked, "error")), (3, "needs_confirmation"));
    let deleted = game.done("delete-file", delete.clone());
    assert_eq!(deleted["warnings"].as_array().unwrap().len(), 1);
    assert!(!game.path("settings.toml").exists());
    game.refused("delete-file", delete);
    game.refused("read-file", which.clone());
    assert_eq!(game.done("undo-file", which)["revision"], made["revision"]);
    let back = fs::read_to_string(game.path("settings.toml")).unwrap();
    assert_eq!(back.trim_end(), settings);
}

#[test]
fn a_project_always_opens_after_a_change() {
    let game = Game::new("settings");
    let file = "isotope.toml";
    let read = |game: &Game| game.done("read-file", json!({ "file": file }));
    let before = read(&game);
    let old = fs::read_to_string(game.path(file)).unwrap();
    let write = |revision: &Value, text: &str| {
        let mut input = text_input(file, text);
        input["revision"] = revision.clone();
        input
    };
    let no_map = old.replace("maps/start.map", "maps/gone.map");
    assert_ne!(old, no_map);
    let error = game.refused("write-file", write(&before["revision"], &no_map));
    assert!(error["line"].is_number(), "{error}");
    let bad = old.clone() + "\nsize = 3";
    game.refused("write-file", write(&before["revision"], &bad));
    game.refused(
        "delete-file",
        json!({ "file": file, "revision": before["revision"] }),
    );
    assert_eq!(fs::read_to_string(game.path(file)).unwrap(), old);

    let with_menu = format!("start_menu = 'main'\n{old}");
    let changed = game.done("write-file", write(&before["revision"], &with_menu));
    assert!(changed["warnings"].to_string().contains("menus/main.toml"));

    // Broken by hand, it can still be repaired, and other files can be written.
    fs::write(game.path(file), &no_map).unwrap();
    let made = game.write("menus/main.toml", MENU);
    assert!(made["warnings"].to_string().contains("gone.map"), "{made}");
    let broken = read(&game);
    game.done("write-file", write(&broken["revision"], &old));
    game.done("check-project", json!({}));
}

#[test]
fn nothing_else_can_be_reached() {
    let game = Game::new("outside");
    let secret = "[secret]\n";
    fs::write(game.0.0.join("a.toml"), secret).unwrap();
    fs::create_dir(game.path(".git")).unwrap();
    fs::write(game.path(".git/config"), secret).unwrap();
    let revision = project::revision(secret.as_bytes());
    let refuse = |file: &str| {
        for command in ["read-file", "undo-file", "redo-file"] {
            game.refused(command, json!({ "file": file }));
        }
        game.refused("write-file", text_input(file, "[a]"));
        for (field, value) in [
            ("lines", json!(["[a]"])),
            ("edits", json!([{ "line": 1, "insert": ["#"] }])),
        ] {
            let command = if field == "lines" {
                "write-file"
            } else {
                "edit-file"
            };
            game.refused(
                command,
                json!({ "file": file, "revision": revision, field: value }),
            );
        }
        game.refused("delete-file", json!({ "file": file, "revision": revision }));
    };
    let absolute = game.0.0.join("a.toml").to_str().unwrap().to_string();
    for file in [
        "../a.toml",
        "menus/../../a.toml",
        "menus/../.git/config",
        ".git/config",
        ".isotope/lock",
        "scripts/.hidden",
        "scripts/more/a.luau",
        "menus/a.txt",
        "maps/start.map",
        "textures/a.toml",
        "a.toml",
        "",
        &absolute,
    ] {
        refuse(file);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        // Also to something inside of the project.
        for (i, target) in [&*absolute, "../.git/config", "../nothing"]
            .iter()
            .enumerate()
        {
            let file = format!("menus/link{i}.toml");
            symlink(target, game.path(&file)).unwrap();
            refuse(&file);
        }
        fs::remove_dir_all(game.path("scripts")).unwrap();
        symlink(".git", game.path("scripts")).unwrap();
        refuse("scripts/config");
        let new = "entity_type(\"a\", \"b\")";
        game.refused("write-file", text_input("scripts/new.luau", new));
        assert!(!game.path("nothing").exists());
        assert_eq!(fs::read_dir(game.path(".git")).unwrap().count(), 1);
    }
    for file in [game.0.0.join("a.toml"), game.path(".git/config")] {
        assert_eq!(fs::read_to_string(file).unwrap(), secret);
    }
    // A folder that is no project.
    fs::create_dir(game.0.0.join("other")).unwrap();
    let args = [
        "write-file",
        "--folder",
        "other",
        "--file",
        "texts/a.toml",
        "--lines",
        "[]",
    ];
    assert_eq!(game.0.json(&args).0, 1);
    assert_eq!(fs::read_dir(game.0.0.join("other")).unwrap().count(), 0);
}

#[test]
fn only_one_of_two_writers_wins() {
    let game = Game::new("writers");
    let file = "texts/german.toml";
    let mut revision = Value::Null;
    // First both make the file, and then both replace the same version.
    for round in 0..4 {
        let inputs = [0, 1].map(|writer| {
            let text = format!("name = '{round}'\ntexts = {{ writer = '{writer}' }}");
            let mut input = text_input(file, &text);
            input["revision"] = revision.clone();
            (input, text + "\n")
        });
        let codes = std::thread::scope(|scope| {
            let game = &game;
            let writers = inputs
                .each_ref()
                .map(|(input, _)| scope.spawn(move || game.call("write-file", input.clone())));
            writers.map(|writer| writer.join().unwrap())
        });
        let winner = codes.iter().position(|(code, _)| *code == 0).unwrap();
        assert_ne!(codes[1 - winner].0, 0, "{codes:?}");
        let written = fs::read_to_string(game.path(file)).unwrap();
        assert_eq!(written, inputs[winner].1);
        revision = codes[winner].1["revision"].clone();
    }
}

/// What is written can always be read, changed and taken back.
#[test]
fn large_files_are_refused_or_fully_usable() {
    let game = Game::new("large");
    let write = |file: &str, text: &str| {
        let mut input = text_input(file, text);
        input["folder"] = json!("game");
        let path = game.0.0.join("input.json");
        fs::write(&path, input.to_string()).unwrap();
        let mut command = game.0.command(&["write-file", "--input", "-", "--json"]);
        let output = command.stdin(fs::File::open(path).unwrap()).output();
        let output = output.unwrap();
        let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.success(), answer)
    };
    let line = |i| format!("text{i} = '{}'\n", "x".repeat(80));
    let texts: String = (0..4000).map(line).collect();
    let texts = format!("name = 'Deutsch'\n[texts]\n{texts}");
    let file = "texts/de.toml";
    let (is_done, made) = write(file, &texts);
    assert!(is_done, "{made}");
    let edit = json!({
        "file": file,
        "revision": made["revision"],
        "edits": [{ "line": 1, "remove": 1, "insert": ["name = 'German'"] }],
    });
    game.done("edit-file", edit);
    game.done("undo-file", json!({ "file": file }));
    assert_eq!(fs::read_to_string(game.path(file)).unwrap(), texts);

    let comments = "# Far more than any material needs\n".repeat(20_000);
    let (is_done, answer) = write("materials/large.toml", &comments);
    assert!(!is_done, "{answer}");
    assert!(!game.path("materials/large.toml").exists());
}
