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
        ("surfaces/metal.toml", "[sounds]", "\n[sound]", 2),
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
    // So can the sound of a surface.
    let made = game.write("surfaces/wood.toml", "[sounds]\nstep = 'creak'");
    assert_eq!(
        text(&made["warnings"][0], "file"),
        "game/surfaces/wood.toml"
    );
    assert!(
        text(&made["warnings"][0], "message").contains("sounds/creak.wav"),
        "{made}"
    );
    // Nothing can name these.
    game.refused(
        "write-file",
        text_input("surfaces/soft wood.toml", "[sounds]"),
    );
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

#[test]
fn several_files_are_written_together_or_not_at_all() {
    let game = Game::new("several");
    let text = "name = 'Deutsch'\ntexts = { play = 'Spielen' }\n";
    let (menu, german) = ("menus/main.toml", "texts/german.toml");
    let files = |files: Value| json!({ "files": files });
    let written = game.done(
        "write-files",
        files(json!([text_input(menu, MENU), text_input(german, text)])),
    );
    assert_eq!(written["files"][0]["file"], "game/menus/main.toml");
    assert_eq!(written["files"][1]["file"], "game/texts/german.toml");
    assert_eq!(fs::read_to_string(game.path(menu)).unwrap(), MENU);
    assert_eq!(fs::read_to_string(game.path(german)).unwrap(), text);
    let revision = &written["files"][0]["revision"];
    assert_eq!(*revision, json!(project::revision(MENU.as_bytes())));

    let shorter = MENU.replace("text = 'Load'", "text = 'Open'");
    let replace = |revision: &Value| {
        let mut input = text_input(menu, &shorter);
        input["revision"] = revision.clone();
        input
    };
    let french = "texts/french.toml";
    let unchanged = || {
        assert_eq!(fs::read_to_string(game.path(menu)).unwrap(), MENU);
        assert!(!game.path(french).exists());
    };
    // One that the game can't read, one that changed meanwhile, and one that is there.
    for (first, second) in [
        (replace(revision), text_input(french, "name = [")),
        (
            text_input(french, text),
            replace(&json!("0123456789abcdef")),
        ),
        (replace(revision), text_input(german, text)),
        (text_input(french, text), text_input(french, text)),
        (text_input(french, text), text_input("../a.toml", text)),
    ] {
        game.refused("write-files", files(json!([first, second])));
        unchanged();
    }
    game.refused("write-files", files(json!([])));

    let both = files(json!([replace(revision), text_input(french, text)]));
    let written = game.done("write-files", both);
    assert_eq!(written["files"][0]["can_undo"], 1);
    assert_eq!(fs::read_to_string(game.path(menu)).unwrap(), shorter);
    assert_eq!(fs::read_to_string(game.path(french)).unwrap(), text);
    game.done("undo-file", json!({ "file": menu }));
    assert_eq!(fs::read_to_string(game.path(menu)).unwrap(), MENU);
}

#[test]
fn pictures_are_deleted_but_nothing_else_that_has_no_versions() {
    let game = Game::new("pictures");
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::create_dir_all(game.path("models")).unwrap();
    fs::create_dir_all(game.path("shots/old.png")).unwrap();
    fs::write(game.0.0.join("a.png"), "theirs").unwrap();
    for file in ["shot.png", "shots/a.png", "icon.png", "textures/wall.png"] {
        fs::write(game.path(file), "a picture").unwrap();
    }
    for file in ["models/drum.glb", "models/drum.blend", "sounds/a.wav"] {
        fs::write(game.path(file), drum).unwrap();
    }
    fs::create_dir(game.path(".git")).unwrap();
    fs::write(game.path(".git/a.png"), "theirs").unwrap();
    let settings = fs::read_to_string(game.path("isotope.toml")).unwrap();
    fs::write(
        game.path("isotope.toml"),
        format!("icon = 'icon.png'\n{settings}"),
    )
    .unwrap();

    let delete = |file: &str| json!({ "file": file });
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut kept = vec![
        "icon.png",
        "shots/old.png",
        "shots",
        "models/drum.glb",
        "models/drum.blend",
        "sounds/a.wav",
        ".git/a.png",
        "../a.png",
        "shots/../../a.png",
    ];
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("../a.png", game.path("link.png")).unwrap();
        symlink("shot.png", game.path("inside.png")).unwrap();
        kept.extend(["link.png", "inside.png"]);
    }
    for file in kept {
        game.refused("delete-file", delete(file));
        assert!(game.path(file).exists(), "{file}");
    }
    let icon = game.refused("delete-file", delete("icon.png"));
    assert!(icon.to_string().contains("icon of the game"), "{icon}");
    let model = game.refused("delete-file", delete("models/drum.glb"));
    assert!(model.to_string().contains("import-models"), "{model}");
    assert_eq!(
        fs::read_to_string(game.0.0.join("a.png")).unwrap(),
        "theirs"
    );

    // Not without the user's permission.
    let args = ["delete-file", "--folder", "game", "--file", "shot.png"];
    assert_ne!(game.0.json(&args).0, 0);
    for file in ["shot.png", "shots/a.png", "textures/wall.png"] {
        let deleted = game.done("delete-file", delete(file));
        assert_eq!(deleted["file"], format!("game/{file}"));
        assert!(!game.path(file).exists());
    }
    game.refused("delete-file", delete("shot.png"));
    // A text still needs the version that was read.
    game.write("menus/main.toml", MENU);
    game.refused("delete-file", delete("menus/main.toml"));
    assert!(game.path("menus/main.toml").exists());
}

#[test]
fn files_and_projects_are_copied_inside_the_workspace() {
    let game = Game::new("copies");
    let agent = &game.0;
    agent.done(&["create-project", "--folder", "other", "--author", "Bob"]);
    let other = |file: &str| agent.0.join("other").join(file);
    fs::write(agent.0.join("a.toml"), "theirs").unwrap();
    fs::create_dir_all(other("sounds/steps/soft")).unwrap();
    fs::create_dir_all(other(".git")).unwrap();
    fs::create_dir_all(other("logs")).unwrap();
    for (file, text) in [
        ("menus/chat.toml", MENU),
        ("sounds/steps/soft/a.wav", "a sound"),
        ("sounds/.hidden", "secret"),
        ("textures/wall.png", "a picture"),
        (".git/config", "secret"),
        ("logs/a.log", "secret"),
        ("server.key", "secret"),
    ] {
        fs::write(other(file), text).unwrap();
    }
    let copy = |files: Value, replace: bool| json!({ "from": "other", "files": files, "replace": replace });
    let copied = game.done(
        "copy-from-project",
        copy(json!(["menus/chat.toml", "sounds"]), false),
    );
    let expected = json!([
        { "file": "game/menus/chat.toml", "replaced": false },
        { "file": "game/sounds/steps/soft/a.wav", "replaced": false },
    ]);
    assert_eq!(copied["files"], expected);
    assert_eq!(
        fs::read_to_string(game.path("menus/chat.toml")).unwrap(),
        MENU
    );
    let sound = fs::read_to_string(game.path("sounds/steps/soft/a.wav"));
    assert_eq!(sound.unwrap(), "a sound");
    assert!(!game.path("sounds/.hidden").exists());

    // One that is there stops all, unless it may be replaced.
    fs::write(game.path("menus/chat.toml"), "mine").unwrap();
    let both = json!(["textures", "menus/chat.toml"]);
    let refused = game.refused("copy-from-project", copy(both.clone(), false));
    assert!(refused.to_string().contains("already exists"), "{refused}");
    assert!(!game.path("textures/wall.png").exists());
    assert_eq!(
        fs::read_to_string(game.path("menus/chat.toml")).unwrap(),
        "mine"
    );
    let copied = game.done("copy-from-project", copy(both, true));
    assert_eq!(copied["files"][0]["replaced"], true);
    assert_eq!(copied["files"][1]["replaced"], false);
    assert_eq!(
        fs::read_to_string(game.path("menus/chat.toml")).unwrap(),
        MENU
    );
    assert!(game.path("textures/wall.png").exists());

    let absolute = agent.0.join("a.toml").to_str().unwrap().to_string();
    for file in [
        "../a.toml",
        "menus/../../a.toml",
        ".git/config",
        ".git",
        "isotope.toml",
        "server.key",
        "logs",
        "logs/a.log",
        "menus/missing.toml",
        "",
        &absolute,
    ] {
        game.refused("copy-from-project", copy(json!(["maps", file]), true));
    }
    game.refused("copy-from-project", copy(json!([]), true));
    for from in ["game", "nothing", "../other", "."] {
        let input = json!({ "from": from, "files": ["maps"], "replace": true });
        game.refused("copy-from-project", input);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = agent.0.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("a.wav"), "theirs").unwrap();
        // Out of the project that has the files, alone and in a folder.
        symlink(outside.join("a.wav"), other("sounds/link.wav")).unwrap();
        symlink(&outside, other("linked")).unwrap();
        for file in ["sounds/link.wav", "linked", "linked/a.wav"] {
            game.refused("copy-from-project", copy(json!([file]), true));
        }
        fs::remove_file(other("sounds/link.wav")).unwrap();
        // Out of the project that gets them.
        fs::remove_dir_all(game.path("sounds")).unwrap();
        symlink(&outside, game.path("sounds")).unwrap();
        game.refused("copy-from-project", copy(json!(["sounds"]), true));
        fs::remove_dir(game.path("music")).unwrap();
        symlink(outside.join("a.wav"), game.path("music")).unwrap();
        fs::remove_file(other("linked")).unwrap();
        fs::create_dir_all(other("music")).unwrap();
        fs::write(other("music/a.wav"), "a sound").unwrap();
        game.refused("copy-from-project", copy(json!(["music"]), true));
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(fs::read_to_string(outside.join("a.wav")).unwrap(), "theirs");
    }

    let whole = json!({ "from": "other", "folder": "third", "name": "Third" });
    let copied = agent.done(&["copy-project", "--input", &whole.to_string()]);
    let left = json!([{
        "file": "other/server.key",
        "line": null,
        "message": "can hold secrets of a server",
        "fix": "leave it where it is",
    }]);
    assert_eq!(copied["warnings"], left);
    let files = copied["files"].as_array().unwrap();
    for file in [
        ".gitignore",
        "isotope.toml",
        "maps/start.map",
        "menus/chat.toml",
    ] {
        assert!(files.contains(&json!(file)), "{file} is not in {copied}");
        let copy = fs::read(agent.0.join("third").join(file)).unwrap();
        assert_eq!(
            copy == fs::read(other(file)).unwrap(),
            file != "isotope.toml"
        );
    }
    let third = fs::read_dir(agent.0.join("third")).unwrap();
    let mut third: Vec<_> = third.map(|entry| entry.unwrap().file_name()).collect();
    third.sort();
    let mut expected = vec![
        ".gitattributes",
        ".gitignore",
        "isotope.toml",
        "maps",
        "menus",
    ];
    expected.extend(["sounds", "textures"]);
    #[cfg(unix)]
    expected.insert(5, "music");
    assert_eq!(third, expected);
    let checked = agent.done(&["check-project", "--folder", "third"]);
    assert_eq!(checked["name"], "Third");
    assert_eq!(
        agent.done(&["check-project", "--folder", "other"])["name"],
        "other"
    );

    // Never into a folder that is there, or out of the workspace.
    assert_ne!(
        agent
            .json(&["copy-project", "--input", &whole.to_string()])
            .0,
        0
    );
    for (from, folder) in [
        ("other", "../fourth"),
        ("../other", "fourth"),
        ("nothing", "fourth"),
    ] {
        let input = json!({ "from": from, "folder": folder }).to_string();
        assert_ne!(agent.json(&["copy-project", "--input", &input]).0, 0);
    }
    assert!(!agent.0.join("fourth").exists());
}

/// An agent that may only reach one project can copy from the one beside it.
#[test]
fn copies_leave_secrets_and_links_where_they_are() {
    let game = Game::new("copied-secrets");
    let agent = &game.0;
    agent.done(&["create-project", "--folder", "other", "--author", "Bob"]);
    let other = |file: &str| agent.0.join("other").join(file);
    for folder in ["keys", "notes/deep", ".git", "logs"] {
        fs::create_dir_all(other(folder)).unwrap();
    }
    for file in [
        "server.key",
        "server.toml",
        "keys/server.key",
        "keys/bans.toml",
        "keys/Server.TOML",
        "notes/deep/server.toml",
        ".git/config",
        "logs/a.log",
    ] {
        fs::write(other(file), "secret").unwrap();
    }
    fs::write(other("keys/readme.txt"), "about keys").unwrap();
    fs::write(other("notes/a.txt"), "a note").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("../server.key", other("notes/key.txt")).unwrap();
        symlink("../.git", other("notes/g")).unwrap();
        symlink("deep", other("notes/folder")).unwrap();
        symlink("a.txt", other("notes/same.txt")).unwrap();
        symlink("notes", other("linked")).unwrap();
        fs::write(other("notes/a:b.txt"), "a note").unwrap();
    }
    let copy = |files: Value| json!({ "from": "other", "files": files });
    let mut named = vec![
        "keys/server.key",
        "keys/bans.toml",
        "keys/Server.TOML",
        "keys/SERVER.KEY",
        "server.toml",
        "notes/deep/server.toml",
        "notes/.hidden",
        "Logs",
    ];
    if cfg!(unix) {
        let links = ["notes/key.txt", "notes/g", "notes/g/config"];
        named.extend(links);
        named.extend(["notes/same.txt", "linked", "linked/a.txt"]);
    }
    for file in named {
        game.refused("copy-from-project", copy(json!(["notes/a.txt", file])));
        assert!(!game.path("notes").exists(), "{file} left something");
    }

    // In a folder, they are left out and named.
    let copied = game.done("copy-from-project", copy(json!(["keys", "notes"])));
    let expected = json!([
        { "file": "game/keys/readme.txt", "replaced": false },
        { "file": "game/notes/a.txt", "replaced": false },
    ]);
    assert_eq!(copied["files"], expected);
    let left = copied["warnings"].as_array().unwrap();
    let left: Vec<_> = left.iter().map(|left| &left["file"]).collect();
    let mut expected = vec![
        "other/keys/Server.TOML",
        "other/keys/bans.toml",
        "other/keys/server.key",
        "other/notes/deep/server.toml",
    ];
    if cfg!(unix) {
        expected.insert(3, "other/notes/a:b.txt");
        let links = ["folder", "g", "key.txt", "same.txt"];
        expected.extend(links.map(|link| ["other/notes/", link].concat().leak() as &str));
    }
    assert_eq!(left, expected, "{copied}");
    let secret = |folder: &std::path::Path| {
        let mut folders = vec![folder.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if fs::read(&path).unwrap() == b"secret" {
                    return Some(path);
                }
            }
        }
        None
    };
    assert_eq!(secret(&agent.0.join("game")), None, "{copied}");

    let whole = json!({ "from": "other", "folder": "third" });
    let copied = agent.done(&["copy-project", "--input", &whole.to_string()]);
    assert_eq!(secret(&agent.0.join("third")), None, "{copied}");
    assert!(agent.0.join("third/notes/a.txt").exists());
    assert!(!agent.0.join("third/notes/g").exists());
    assert!(!agent.0.join("third/linked").exists());
    let left = copied["warnings"].to_string();
    assert!(left.contains("other/server.toml"), "{left}");
    assert_eq!(left.contains("other/linked"), cfg!(unix), "{left}");
}

/// Reading it takes thousands of times its size.
#[test]
fn a_project_with_huge_settings_gets_no_new_name() {
    let game = Game::new("huge-settings");
    let agent = &game.0;
    let settings = game.path("isotope.toml");
    let mut text = fs::read_to_string(&settings).unwrap();
    text.push_str(&"# a comment\n".repeat(6000));
    fs::write(&settings, text).unwrap();
    let whole = json!({ "from": "game", "folder": "second", "name": "Second" });
    let (code, refused) = agent.json(&["copy-project", "--input", &whole.to_string()]);
    assert_ne!(code, 0, "{refused}");
    assert!(refused.to_string().contains("is larger than"), "{refused}");
    assert!(!agent.0.join("second").exists());
}
