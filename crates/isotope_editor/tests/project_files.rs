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
        self.0.json(&[command, "--input", &input.to_string()])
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
