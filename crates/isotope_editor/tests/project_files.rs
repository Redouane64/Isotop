// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Edits of maps that are only tried, and files of a project that get another name or a
//! copy.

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

    fn text(&self, file: &str) -> String {
        fs::read_to_string(self.path(file)).unwrap()
    }

    fn call(&self, command: &str, input: Value) -> (i32, Value) {
        let mut input = input;
        input["folder"] = json!("game");
        let input = input.to_string();
        let mut args = vec![command, "--input", &input];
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
        let lines: Vec<&str> = text.lines().collect();
        self.done("write-file", json!({ "file": file, "lines": lines }))
    }

    /// Puts lines in front of those that the settings have.
    fn choose(&self, lines: &str, tables: &str) {
        let old = self.text("isotope.toml");
        fs::write(self.path("isotope.toml"), format!("{lines}{old}\n{tables}")).unwrap();
    }

    fn create_map(&self, map: &str, lines: &[&str]) -> Value {
        self.done("create-map", json!({ "map": map, "lines": lines }))
    }
}

const MAP: &str = "maps/cellar.map";
const LINES: [&str; 8] = [
    "isotope-map 1",
    "spawn at 0 0 0",
    "box min -4 -4 -1  max 4 4 0  texture tiles",
    "entity door  name hall  touch true",
    "box min 1 -1 0  max 1.2 1 2  texture metal  entity hall",
    "entity button  name bell  target cellar",
    "box min 2 -1 1  max 2.2 1 2  texture metal  entity bell",
    "entity door  name lost",
];

#[test]
fn a_trial_says_what_an_edit_would_do_and_writes_nothing() {
    let game = Game::new("trial");
    let made = game.create_map(MAP, &LINES);
    let before = game.text(MAP);
    let mut input = json!({
        "map": MAP,
        "revision": made["revision"],
        "edits": [
            // The button on line 6 stays wrong. The one here is a new mistake.
            { "line": 9, "insert": ["# end", "entity button  name late  target hal"] },
            { "line": 2, "insert": ["ambient 9 9 9"] },
            // The door without shapes goes, and a texture is misspelled.
            { "line": 8, "remove": 1 },
            { "line": 3, "remove": 1, "insert": ["box min -4 -4 -1  max 4 4 0  texture tils"] },
        ],
        "only_try": true,
    });
    let tried = game.done("edit-map", input.clone());
    assert_eq!(game.text(MAP), before);
    assert_eq!(
        (&tried["written"], &tried["revision"], &tried["can_undo"]),
        (&json!(false), &made["revision"], &json!(0))
    );
    let inserted = json!([
        { "edit": 0, "first": 9, "last": 10 },
        { "edit": 1, "first": 2, "last": 2 },
        { "edit": 3, "first": 4, "last": 4 },
    ]);
    assert_eq!(tried["inserted"], inserted);
    let preview = &tried["preview"];
    assert_eq!(preview["line_count"], 10);
    let removed = json!([{ "line": 3, "text": LINES[2] }, { "line": 8, "text": LINES[7] }]);
    assert_eq!(preview["removed"], removed);
    assert_eq!(preview["inserted"][3]["line"], 10);

    let places = |problems: &Value| -> Vec<(String, Value)> {
        let problems = problems.as_array().unwrap().iter();
        let place = |problem: &Value| {
            let file = problem["file"].as_str().unwrap().into();
            (file, problem["line"].clone())
        };
        problems.map(place).collect()
    };
    let map = format!("game/{MAP}");
    let texture = "game/textures/tils.png".to_string();
    let new = places(&tried["warnings"]);
    // A button also wants shapes.
    let expected = [
        (texture, json!(null)),
        (map.clone(), json!(10)),
        (map.clone(), json!(10)),
    ];
    assert_eq!(new, expected, "{tried}");
    assert!(tried["warnings"].to_string().contains("hal"), "{tried}");
    assert_eq!(places(&tried["solved"]), [(map, json!(8))], "{tried}");

    // The real edit says the same.
    input["only_try"] = json!(false);
    let edited = game.done("edit-map", input);
    assert_ne!(game.text(MAP), before);
    assert_eq!(edited["written"], true);
    assert_eq!(edited["preview"], json!(null));
    for same in ["inserted", "warnings", "solved"] {
        assert_eq!(edited[same], tried[same]);
    }
    let compiled = json!({ "map": MAP, "quality": "preview" });
    let compiled = game.done("compile-map", compiled)["warnings"].to_string();
    for warning in edited["warnings"].as_array().unwrap() {
        let message = warning["message"].as_str().unwrap();
        assert!(
            compiled.contains(&message.replace('"', "\\\"")),
            "{compiled}"
        );
    }
}

#[test]
fn a_trial_refuses_what_the_edit_would_refuse() {
    let game = Game::new("refused-trial");
    let made = game.create_map(MAP, &LINES);
    let input = json!({
        "map": MAP,
        "revision": made["revision"],
        "edits": [{ "line": 3, "insert": ["bax"] }],
        "only_try": true,
    });
    let error = game.refused("edit-map", input);
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .ends_with("in the line: bax")
    );

    // By hand, someone broke the map. Repairing it solves that.
    let broken = [&LINES[..], &["bax"]].concat().join("\n");
    fs::write(game.path(MAP), &broken).unwrap();
    let repair = json!({
        "map": MAP,
        "revision": project::revision(broken.as_bytes()),
        "edits": [{ "line": 9, "remove": 1 }],
    });
    let repaired = game.done("edit-map", repair);
    let solved = &repaired["solved"][0];
    assert_eq!(solved["line"], 9, "{repaired}");
    // So everything that is still wrong is news.
    assert_eq!(repaired["warnings"].as_array().unwrap().len(), 2);
}

#[test]
fn a_trial_shows_the_lines_of_a_group() {
    let game = Game::new("group-trial");
    let made = game.create_map(MAP, &LINES);
    let revision = &made["revision"];
    let group = "groups/door.group";
    let save = json!({ "map": MAP, "revision": revision, "lines": [5], "group": group });
    game.done("save-group", save);
    let place = json!({
        "map": MAP, "revision": revision, "group": group, "at": [-2, 2, 0], "only_try": true,
    });
    let tried = game.done("place-group", place);
    let inserted = &tried["preview"]["inserted"];
    assert_eq!(inserted[0]["line"], 9);
    assert!(inserted[0]["text"].as_str().unwrap().contains("hall-2"));
    assert_eq!(game.text(MAP).lines().count(), LINES.len());
}

fn from_to(file: &str, to: &str) -> Value {
    json!({ "file": file, "to": to })
}

fn places(list: &Value) -> Vec<(&str, u64)> {
    let list = list.as_array().unwrap().iter();
    list.map(|place| {
        (
            place["file"].as_str().unwrap(),
            place["line"].as_u64().unwrap(),
        )
    })
    .collect()
}

#[test]
fn everything_that_names_a_map_follows_its_new_name() {
    let game = Game::new("rename-map");
    game.choose("", "[maps.'maps/start.map'] # mine\nuse_hint = false\n");
    let menu =
        "[[panels]]\nparts = [{ kind = 'button', text = 'Go', does = 'play maps/start.map' }]";
    game.write("menus/main.toml", menu);
    let script = "entity_type(\"a\", \"b\")\nlocal next = \"maps/start.map\"\n";
    game.write("scripts/a.luau", script);
    let start = "maps/start.map";
    let old = game.text(start);
    let read = game.done("read-map", json!({ "map": start, "to": 1 }));
    let edit = json!({
        "map": start, "revision": read["revision"], "edits": [{ "line": 2, "insert": ["# one"] }],
    });
    let edited = game.done("edit-map", edit);
    let settings = game.text("isotope.toml");

    let hall = "maps/hall.map";
    let renamed = game.done("rename-file", from_to(start, hall));
    assert_eq!(renamed["file"], "game/maps/hall.map");
    assert_eq!(renamed["revision"], edited["revision"]);
    assert_eq!(renamed["keeps_history"], true);
    assert_eq!(renamed["warnings"], json!([]));
    assert_eq!(places(&renamed["mentions"]), [("game/scripts/a.luau", 2)]);
    let changed = renamed["changed"].as_array().unwrap();
    assert_eq!(changed.len(), 2, "{renamed}");
    let now = game.text("isotope.toml");
    assert_eq!(now, settings.replace(start, hall));
    assert_eq!(changed[0]["revision"], project::revision(now.as_bytes()));
    assert!(
        game.text("menus/main.toml")
            .contains("does = 'play maps/hall.map'")
    );
    assert_eq!(game.text("scripts/a.luau"), script);
    assert!(!game.path(start).exists());
    let maps = game.done("list-maps", json!({}));
    assert_eq!(maps["start_map"], hall);

    // The history came along, and the way back is the same command.
    game.done("rename-file", from_to(hall, start));
    assert_eq!(game.text("isotope.toml"), settings);
    game.done("undo-map", json!({ "map": start }));
    assert_eq!(game.text(start), old);
}

#[test]
fn a_new_name_never_takes_the_place_of_a_file() {
    let game = Game::new("rename-taken");
    let made = game.create_map(MAP, &LINES);
    let start = game.text("maps/start.map");
    for command in ["rename-file", "copy-file"] {
        for (from, to) in [
            (MAP, "maps/start.map"),
            (MAP, MAP),
            (MAP, "groups/a.group"),
            (MAP, "cellar.map"),
            (MAP, "maps/gone/a.map"),
            ("maps/gone.map", "maps/new.map"),
            ("isotope.toml", "settings.toml"),
        ] {
            game.refused(command, from_to(from, to));
        }
    }
    assert_eq!(game.text(MAP), LINES.join("\n") + "\n");
    assert_eq!(game.text("maps/start.map"), start);

    // The settings already say something about a map with the new name.
    game.choose("", "[maps.'maps/a.map']\n[maps.'maps/cellar.map']\n");
    let settings = game.text("isotope.toml");
    let error = game.refused("rename-file", from_to(MAP, "maps/a.map"));
    assert_eq!(error["file"], "game/isotope.toml");
    assert_eq!(game.text("isotope.toml"), settings);
    assert!(game.path(MAP).exists() && !game.path("maps/a.map").exists());

    // The versions of a deleted map stay with its name.
    let delete = json!({ "file": MAP, "revision": made["revision"] });
    game.done("delete-file", delete);
    let copied = game.done("copy-file", from_to("maps/start.map", "maps/b.map"));
    let renamed = game.done("rename-file", from_to("maps/b.map", MAP));
    assert_eq!(renamed["keeps_history"], false);
    assert_eq!(renamed["revision"], copied["revision"]);
}

#[test]
fn a_menu_that_names_itself_gets_its_new_name() {
    let game = Game::new("rename-menu");
    let menu = "[[panels]]\nparts = [{ kind = 'button', text = 'Again', does = 'open main' }]";
    game.write("menus/main.toml", menu);
    game.write("menus/other.toml", "like = 'main'\n[[panels]]\nparts = []");
    game.choose("start_menu = \"main\"\n", "[play]\npause_menu = \"main\"\n");
    let renamed = game.done(
        "rename-file",
        from_to("menus/main.toml", "menus/first.toml"),
    );
    assert_eq!(renamed["warnings"], json!([]));
    assert_eq!(renamed["changed"].as_array().unwrap().len(), 3);
    let text = game.text("menus/first.toml");
    assert!(text.contains("'open first'"), "{text}");
    assert_eq!(renamed["revision"], project::revision(text.as_bytes()));
    assert!(game.text("menus/other.toml").starts_with("like = 'first'"));
    let settings = game.text("isotope.toml");
    assert_eq!(settings.matches("menu = \"first\"").count(), 2);

    // A name that no menu can have.
    game.refused("rename-file", from_to("menus/first.toml", "menus/A b.toml"));
}

#[test]
fn maps_say_which_lines_name_a_renamed_material() {
    let game = Game::new("rename-material");
    game.write("materials/mud.toml", "texture = 'tiles'");
    let floor = LINES[2].replace("tiles", "mud");
    game.create_map(MAP, &[LINES[0], LINES[1], &floor]);
    let renamed = game.done(
        "rename-file",
        from_to("materials/mud.toml", "materials/floor.toml"),
    );
    assert_eq!(places(&renamed["mentions"]), [("game/maps/cellar.map", 3)]);

    // Two scripts that define the same are a problem of the copy.
    game.write("scripts/a.luau", "entity_type(\"a\", \"b\")");
    let copied = game.done("copy-file", from_to("scripts/a.luau", "scripts/b.luau"));
    assert_eq!(game.text("scripts/b.luau"), game.text("scripts/a.luau"));
    assert_eq!(copied["warnings"].as_array().unwrap().len(), 1);
}

#[test]
fn deleted_maps_and_groups_come_back() {
    let game = Game::new("delete-map");
    let made = game.create_map(MAP, &LINES);
    let group = "groups/a.group";
    let save = json!({ "map": MAP, "revision": made["revision"], "lines": [3], "group": group });
    game.done("save-group", save);
    let copy = "groups/b.group";
    let copied = game.done("copy-file", from_to(group, copy));
    let read = game.done("read-file", json!({ "file": copy }));
    assert_eq!(read["revision"], copied["revision"]);

    let start = game.done("read-map", json!({ "map": "maps/start.map" }));
    let which = json!({ "file": "maps/start.map", "revision": start["revision"] });
    let error = game.refused("delete-file", which);
    assert!(error["fix"].as_str().unwrap().contains("start_map"));

    for (file, revision, undo) in [
        (MAP, &made["revision"], ("undo-map", json!({ "map": MAP }))),
        (
            copy,
            &copied["revision"],
            ("undo-file", json!({ "file": copy })),
        ),
    ] {
        let old = game.text(file);
        let which = json!({ "file": file, "revision": "0123456789abcdef" });
        game.refused("delete-file", which);
        // Without the permission of the person.
        let input = json!({ "folder": "game", "file": file, "revision": revision });
        let (code, _) = game.0.json(&["delete-file", "--input", &input.to_string()]);
        assert_eq!(code, 3);
        assert!(game.path(file).exists());
        game.done("delete-file", input);
        assert!(!game.path(file).exists());
        game.done(undo.0, undo.1);
        assert_eq!(game.text(file), old);
    }
}

#[cfg(unix)]
#[test]
fn links_get_no_new_name() {
    let game = Game::new("rename-links");
    let secret = game.0.0.join("secret");
    fs::write(&secret, "isotope-map 1\n").unwrap();
    std::os::unix::fs::symlink(&secret, game.path("maps/link.map")).unwrap();
    std::os::unix::fs::symlink("start.map", game.path("maps/inner.map")).unwrap();
    for map in ["maps/link.map", "maps/inner.map"] {
        game.refused("rename-file", from_to(map, "maps/new.map"));
        assert!(!game.path("maps/new.map").exists());
        assert!(game.path(map).is_symlink());
    }
    game.refused("copy-file", from_to("maps/link.map", "maps/new.map"));
}

#[test]
fn a_map_lists_only_the_files_that_it_uses() {
    let game = Game::new("used-files");
    let menus = "start_menu = \"main\"\n";
    let tables = "[maps.\"maps/cellar.map\"]\npause_menu = \"pause\"\ncontrols = \"swim\"\n\
                  view_scripts = [\"depth\"]\n";
    game.choose(menus, tables);
    let opens = |menu: &str| {
        format!("[[panels]]\nparts = [{{ kind = 'button', text = 'Go', does = 'open {menu}' }}]")
    };
    let add = |file: &str, text: &str| {
        fs::create_dir_all(game.path(file).parent().unwrap()).unwrap();
        fs::write(game.path(file), text).unwrap();
    };
    add("menus/main.toml", &opens("options"));
    // Two that open each other.
    add("menus/pause.toml", &opens("options"));
    add("menus/options.toml", &opens("pause"));
    add("menus/other.toml", "panels = [{}]");
    // One with a mistake is still used.
    add("controls/swim.toml", "nonsense");
    add("controls/drive.toml", "");
    add("texts/german.toml", "");
    add("materials/wet.toml", "texture = \"tiles\"");
    add("materials/dry.toml", "texture = \"tiles\"");
    add("view-scripts/depth.luau", "function draw() end");
    add("view-scripts/speed.luau", "function draw() end");
    // Its scripts create bubbles, and these leave a lamp.
    add(
        "scripts/pump.luau",
        "entity_type('pump', '')\nlocal made = 'bubble'",
    );
    add(
        "scripts/round.luau",
        "entity_type('bubble', '')\nlocal left = \"lamp\"",
    );
    add("scripts/car.luau", "entity_type('car', '')");
    add("item-scripts/lamp.luau", "");
    add("item-scripts/wheel.luau", "");
    let map = "maps/cellar.map";
    game.create_map(
        map,
        &[
            "isotope-map 1",
            "spawn at 0 0 0",
            "box min -4 -4 -1  max 4 4 0  texture wet",
            "entity pump  name car",
        ],
    );
    let files = |input: Value| -> Vec<String> {
        let list = game.done("list-files", input);
        let list = list["files"].as_array().unwrap().iter();
        list.map(|file| file["file"].as_str().unwrap().into())
            .collect()
    };
    let used = [
        "controls/swim.toml",
        "isotope.toml",
        "item-scripts/lamp.luau",
        "materials/wet.toml",
        "menus/main.toml",
        "menus/options.toml",
        "menus/pause.toml",
        "scripts/pump.luau",
        "scripts/round.luau",
        "texts/german.toml",
        "view-scripts/depth.luau",
    ];
    assert_eq!(files(json!({ "map": map })), used);
    assert_eq!(files(json!({})).len(), used.len() + 6);
    game.refused("list-files", json!({ "map": "maps/gone.map" }));
}
