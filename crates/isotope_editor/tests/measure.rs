// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What `measure-game` says about a map with one room.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;

const ROOM: &str = "isotope-map 1\nspawn at 0 0 0 facing 0\n\
    box min -4 -4 -1  max 4 4 0  texture tiles\nbox min -4 -4 3  max 4 4 4  texture tiles\n\
    box min -5 -4 0  max -4 4 3  texture tiles\nbox min 4 -4 0  max 5 4 3  texture tiles\n\
    box min -4 -5 0  max 4 -4 3  texture tiles\nbox min -4 4 0  max 4 5 3  texture tiles\n";

fn game(test: &str) -> Agent {
    let agent = Agent::new(test);
    agent.create_game();
    fs::write(agent.0.join("game/maps/room.map"), ROOM).unwrap();
    agent
}

fn measure(agent: &Agent, change: Value) -> (i32, Value) {
    let mut input = json!({
        "folder": "game",
        "map": "maps/room.map",
        "renderer": "soft",
        "size": [100, 100],
        "moves": [{ "seconds": 0.2 }],
    });
    for (name, value) in change.as_object().unwrap() {
        input[name] = value.clone();
    }
    agent.json(&["measure-game", "--input", &input.to_string()])
}

#[test]
fn a_report_says_where_the_time_goes() {
    let agent = game("measure");
    let moves = json!([
        { "seconds": 0.1, "forward": 1 },
        { "seconds": 0.1, "facing": 90, "jump": true, "use": true, "duck": true },
    ]);
    let (code, measured) = measure(&agent, json!({ "moves": moves }));
    assert_eq!(code, 0, "{measured}");
    assert_eq!(measured["map"], "game/maps/room.map");
    assert_eq!(measured["renderer"], "soft");
    assert_eq!(measured["warnings"], json!([]));
    // 60 in a second, without those before the first move.
    assert_eq!(measured["frames"], 12);
    assert!(measured["seconds"].as_f64().unwrap() > 0.0);
    assert!(measured["frame"]["average"].as_f64().unwrap() > 0.0);
    let named = |list: &str, name: &str| {
        let list = measured[list].as_array().unwrap();
        let found = list.iter().find(|entry| entry["name"] == name);
        found.unwrap_or_else(|| panic!("no {name} in {measured}"))
    };
    assert!(named("times", "game_client")["average"].as_f64().unwrap() > 0.0);
    if cfg!(any(target_os = "linux", windows)) {
        assert!(named("counts", "Memory")["last"].as_u64().unwrap() > 0);
    }
    assert_eq!(measured["slowest"].as_array().unwrap().len(), 10);
}

/// A display ends the game as soon as the player walks and sounds the horn.
#[test]
fn moves_and_view_scripts_work_as_in_the_game() {
    let agent = game("measure-moves");
    let write = |file: &str, text: &str| {
        let file = agent.0.join("game").join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    write(
        "controls/usual.toml",
        "[horn]\nkeys = ['wheel up', 'mouse left']",
    );
    let settings = agent.0.join("game/isotope.toml");
    let settings = fs::read_to_string(settings).unwrap();
    assert!(!settings.contains("[play]"), "{settings}");
    write(
        "isotope.toml",
        &format!("{settings}\n[play]\ncontrols = 'usual'\n"),
    );
    let script = "function draw()
        if was_pressed('horn') and vector.magnitude(own_speed()) > 1 then request('quit') end
    end";
    write("view-scripts/horn.luau", script);
    let frames = |last: Value| {
        let moves = json!([{ "seconds": 0.1 }, { "seconds": 0.2, "forward": 1 }, last]);
        let (code, measured) = measure(&agent, json!({ "moves": moves }));
        assert_eq!(code, 0, "{measured}");
        measured["frames"].as_u64().unwrap()
    };
    assert_eq!(frames(json!({ "seconds": 0.5, "forward": 1 })), 48);
    let horn = frames(json!({ "seconds": 0.5, "forward": 1, "actions": ["horn"] }));
    assert!((18..30).contains(&horn), "{horn}");

    // These controls have nothing to jump with.
    let jump = json!([{ "seconds": 0.1, "jump": true }]);
    let (_, error) = measure(&agent, json!({ "moves": jump }));
    assert_eq!(error["problems"][0]["field"], "moves[0].jump", "{error}");
}

#[test]
fn wrong_input_is_explained() {
    let agent = game("measure-wrong");
    let problem = |change: Value| {
        let (code, error) = measure(&agent, change);
        assert_eq!(
            (code, &error["error"]),
            (2, &json!("invalid_input")),
            "{error}"
        );
        error["problems"][0]["field"].as_str().unwrap().to_string()
    };
    assert_eq!(problem(json!({ "size": [1, 100] })), "size[0]");
    assert_eq!(problem(json!({ "moves": [] })), "moves");
    assert_eq!(problem(json!({ "delay": 1001 })), "delay");
    assert_eq!(problem(json!({ "loss": 51 })), "loss");
    assert_eq!(problem(json!({ "moves": [{ "seconds": 0 }] })), "moves");
    let fly = json!([{ "seconds": 0.1, "actions": ["fly"] }]);
    assert_eq!(problem(json!({ "moves": fly })), "moves[0].actions");

    let (code, error) = measure(&agent, json!({ "renderer": "crayon" }));
    assert_eq!(code, 1);
    assert!(error["fix"].as_str().unwrap().contains("soft"), "{error}");
    let (code, error) = measure(&agent, json!({ "map": "maps/none.map" }));
    assert_eq!(code, 1);
    assert!(
        error["file"].as_str().unwrap().contains("none.map"),
        "{error}"
    );
}

#[test]
#[ignore = "needs Session::health, which is only a stub so far"]
fn a_bad_connection_is_measured_in_the_time_of_the_game() {
    let agent = game("measure-network");
    let input = json!({ "delay": 300, "loss": 10, "moves": [{ "seconds": 4, "forward": 1 }] });
    let (code, measured) = measure(&agent, input);
    assert_eq!(code, 0, "{measured}");
    assert_eq!(measured["frames"], 240);
    let network = &measured["network"];
    let number = |name: &str| {
        network[name]
            .as_f64()
            .unwrap_or_else(|| panic!("{measured}"))
    };
    assert!((300.0..360.0).contains(&number("delay_ms")), "{network}");
    assert!(number("to_player_bytes_per_second") > 0.0);
    assert!(number("from_player_bytes_per_second") > 0.0);
}
