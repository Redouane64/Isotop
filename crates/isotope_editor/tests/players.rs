// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Several players in `run-game` and `screenshot`.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;

/// Two halves of a hall with a wall between them. Whoever stands on the plate in the first
/// half holds the door open.
const VAULT: &str = "\
    isotope-map 1\n\
    spawn at 0 0 0 facing 0\n\
    spawn at 0 3 0 facing 0\n\
    spawn at 0 6 0 facing 0\n\
    box min -9 -9 -1  max 15 9 0  texture tiles\n\
    box min 6 -9 0  max 6.4 2 3  texture stone\n\
    box min 6 4 0  max 6.4 9 3  texture stone\n\
    entity door  name vault  move \"0 0 2.5\"  speed 5  wait 0\n\
    box min 6 2 0  max 6.4 4 3  texture metal  entity vault\n\
    entity trigger  min \"2 -5 0\"  max \"4 -3 2\"  target vault  holds true\n\
    light at 0 0 2.5  color 255 255 255  brightness 4  radius 20\n";

fn vault(test: &str) -> Agent {
    let agent = Agent::new(test);
    agent.create_game();
    fs::write(agent.0.join("game/maps/vault.map"), VAULT).unwrap();
    agent
}

fn input(players: Value) -> Value {
    json!({ "folder": "game", "map": "maps/vault.map", "players": players })
}

fn play(agent: &Agent, players: Value) -> Value {
    agent.done(&["run-game", "--input", &input(players).to_string()])
}

/// Stands on the plate until the other one is through.
fn holder() -> Value {
    json!({ "name": "anna", "moves": [
        { "to": [3, -4] },
        { "until": { "player": "ben", "finished": 2 }, "seconds": 20 },
    ] })
}

/// Goes through the door once it is open.
fn walker() -> Value {
    json!({ "name": "ben", "moves": [
        { "until": { "entity": "vault", "is": "rested" }, "seconds": 5 },
        { "to": [9, 3], "seconds": 5 },
    ] })
}

fn x(place: &Value) -> f64 {
    place["position"][0].as_f64().unwrap()
}

#[test]
fn one_player_holds_a_door_open_for_another() {
    let agent = vault("players-plate");
    let played = play(&agent, json!([holder(), walker()]));
    assert_eq!(played["missed"], json!([]), "{played}");
    assert!(played.get("start").is_none() && played.get("after").is_none());
    let [anna, ben] = [0, 1].map(|i| &played["players"][i]);
    assert_eq!(
        (&anna["name"], &ben["name"]),
        (&json!("anna"), &json!("ben"))
    );
    assert_eq!(anna["start"]["position"], json!([0.0, 0.0, 0.0]));
    assert_eq!(ben["start"]["position"], json!([0.0, 3.0, 0.0]));
    assert_eq!(ben["joined"], 0.0);
    assert!(ben.get("left").is_none());
    assert_eq!(anna["after"][0]["reached"], true);
    assert_eq!(anna["after"][1]["happened"], true);
    assert_eq!(ben["after"][0]["happened"], true);
    assert!(ben["after"][0].get("reached").is_none());
    assert!((x(&ben["after"][1]) - 9.0).abs() < 0.1, "{played}");
    // They were busy at the same time.
    let seconds = |after: &Value| after["seconds"].as_f64().unwrap();
    let done = seconds(&ben["after"][1]);
    assert!((done - seconds(&anna["after"][1])).abs() < 0.05, "{played}");
    assert!(done < 5.0, "{played}");

    // Anna is behind all of it.
    let events = played["events"].as_array().unwrap();
    let moved = |event: &&Value| event["name"] == "vault" && event["what"] == "moved";
    let moved = events.iter().find(moved).unwrap();
    assert_eq!(moved["player"], "anna", "{played}");

    // The same again.
    assert_eq!(play(&agent, json!([holder(), walker()])), played);
}

#[test]
fn a_test_says_what_did_not_happen() {
    let agent = vault("players-missed");
    // Nobody stands on the plate.
    let idle = json!({ "name": "anna", "moves": [{ "seconds": 1 }] });
    let played = play(&agent, json!([idle, walker()]));
    assert_eq!(
        played["missed"][0],
        json!({
            "player": "ben",
            "move": 0,
            "message": "vault had not come to rest after 5 seconds",
        })
    );
    let blocked = &played["missed"][1];
    assert_eq!(blocked["move"], 1);
    let message = blocked["message"].as_str().unwrap();
    assert!(
        message.starts_with("was at 5.59 3 after 5 seconds, 3.41 m from 9 3"),
        "{message}"
    );
    assert_eq!(played["missed"].as_array().unwrap().len(), 2, "{played}");
    let ben = &played["players"][1]["after"];
    assert_eq!(ben[0]["happened"], false);
    assert_eq!(ben[0]["seconds"], 5.0);
    assert_eq!(ben[1]["reached"], false);

    let waits = json!({ "name": "ben", "moves": [
        { "until": { "entity": "valut", "is": "moved" }, "seconds": 0.5 },
        { "until": { "player": "anna", "at": [5, 0] }, "seconds": 0.5 },
        { "until": { "player": "anna", "finished": 1 }, "seconds": 0 },
    ] });
    let anna = json!({ "name": "anna", "moves": [{ "seconds": 4 }] });
    let played = play(&agent, json!([anna, waits]));
    let missed = played["missed"].as_array().unwrap().iter();
    let missed: Vec<_> = missed.map(|m| m["message"].as_str().unwrap()).collect();
    assert_eq!(
        missed,
        [
            "valut had not moved after 0.5 seconds. Nothing has this name now",
            "anna was at 0 0 0 after 0.5 seconds, 5 m from 5 0",
            "anna had finished 0 moves after 0 seconds, not 1",
        ]
    );
}

#[test]
fn the_order_of_the_players_does_not_decide_what_they_see() {
    let agent = vault("players-order");
    // The time runs out in the same tick.
    let anna = json!({ "name": "anna", "moves": [
        { "seconds": 2, "until": { "player": "ben", "finished": 1 } },
    ] });
    let ben = json!({ "name": "ben", "moves": [{ "seconds": 2 }] });
    for players in [json!([anna, ben]), json!([ben, anna])] {
        let played = play(&agent, players);
        assert_eq!(played["missed"], json!([]), "{played}");
    }
    // Each waits for the other.
    let other = json!({ "name": "ben", "moves": [
        { "seconds": 2, "until": { "player": "anna", "finished": 1 } },
    ] });
    let played = play(&agent, json!([anna, other]));
    let missed = played["missed"].as_array().unwrap();
    assert_eq!(missed.len(), 2, "{played}");
}

#[test]
fn players_wait_for_places_and_for_what_happens_from_now_on() {
    let agent = vault("players-waits");
    let players = json!([
        { "name": "anna", "moves": [
            { "to": [3, -4] },
            { "seconds": 1 },
            { "to": [0, -4] },
            { "until": { "player": "ben", "finished": 2 } },
            { "to": [3, -4] },
        ] },
        { "name": "ben", "moves": [
            { "until": { "player": "anna", "at": [3, -4, 0], "within": 1 } },
            { "seconds": 3 },
            // That was long ago.
            { "until": { "entity": "vault", "is": "moved" } },
            { "until": { "entity": "vault", "is": "moved", "from_now": true } },
        ] },
    ]);
    let played = play(&agent, players);
    assert_eq!(played["missed"], json!([]), "{played}");
    let [anna, ben] = [0, 1].map(|i| {
        let after = played["players"][i]["after"].as_array().unwrap().iter();
        let seconds = after.map(|after| after["seconds"].as_f64().unwrap());
        seconds.collect::<Vec<_>>()
    });
    assert!(ben[0] < anna[0], "{played}");
    assert!(ben[2] - ben[1] < 0.05, "{played}");
    assert!(ben[3] - ben[2] > 0.2 && ben[3] <= anna[4], "{played}");
}

#[test]
fn players_join_later_and_leave_on_a_bad_connection() {
    let agent = vault("players-join");
    let players = json!([
        { "name": "anna", "leaves": true, "moves": [{ "seconds": 2, "forward": 0.2 }] },
        { "name": "ben", "joins_after": 1, "delay": 200, "loss": 5,
          "start": { "position": [0, -6, 1.6], "facing": 0 },
          "moves": [
            { "to": [3, -6] },
            { "until": { "player": "anna", "at": [0, 0], "within": 50 }, "seconds": 0.5 },
        ] },
        { "name": "cleo", "moves": [
            { "until": { "player": "ben", "finished": 0 } },
            { "until": { "player": "ben", "finished": 2 } },
        ] },
    ]);
    let played = play(&agent, players.clone());
    let [anna, ben, cleo] = [0, 1, 2].map(|i| &played["players"][i]);
    assert_eq!(anna["left"], 2.0, "{played}");
    let joined = ben["joined"].as_f64().unwrap();
    // Asking and joining each take the way there and back.
    assert!((1.4..2.5).contains(&joined), "{played}");
    assert_eq!(ben["start"]["position"][1], -6.0, "{played}");
    assert_eq!(ben["after"][0]["reached"], true, "{played}");
    assert!((x(&ben["after"][0]) - 3.0).abs() < 0.1, "{played}");
    let waited = cleo["after"][0]["seconds"].as_f64().unwrap();
    assert!((waited - joined).abs() < 0.05, "{played}");
    // Ben waits for somebody who has left.
    assert_eq!(
        played["missed"],
        json!([{
            "player": "ben",
            "move": 1,
            "message": "anna was not in the game after 0.5 seconds",
        }])
    );
    assert_eq!(play(&agent, players), played);
}

#[test]
fn a_result_says_what_players_carry() {
    let agent = vault("players-carry");
    let crate_ = "entity pushable  name box  carry true\n\
        box min 1.2 -0.2 0  max 1.6 0.2 0.4  texture wood  entity box\n";
    fs::write(
        agent.0.join("game/maps/vault.map"),
        format!("{VAULT}{crate_}"),
    )
    .unwrap();
    let played = play(
        &agent,
        json!([
            { "name": "anna", "moves": [
                { "seconds": 0.2, "pitch": -45 },
                { "seconds": 0.5, "use": true },
            ] },
            { "name": "ben" },
        ]),
    );
    let after = &played["players"][0]["after"];
    assert!(after[0].get("carries").is_none(), "{played}");
    assert_eq!(after[1]["carries"], "box", "{played}");
    assert_eq!(played["players"][1]["after"], json!([]));
}

#[test]
fn events_name_who_broke_something_and_chance_is_the_same_each_time() {
    let agent = vault("players-events");
    let scripts = agent.0.join("game/scripts");
    fs::create_dir_all(&scripts).unwrap();
    let dice = "entity_type(\"dice\", \"Rolls\")\n\
        function activated(self)\n\tlog(tostring(random(0, 1)))\nend\n";
    fs::write(scripts.join("dice.luau"), dice).unwrap();
    let more = "entity breakable  name pane  touch true  target dice\n\
        box min 1.5 2 0  max 1.6 4 2  texture metal  entity pane\n\
        entity dice  name dice\n";
    fs::write(
        agent.0.join("game/maps/vault.map"),
        format!("{VAULT}{more}"),
    )
    .unwrap();
    let players = json!([
        { "name": "anna" },
        { "name": "ben", "moves": [
            { "forward": 1, "until": { "entity": "pane", "is": "broke" } },
            { "until": { "entity": "dice", "is": "logged" } },
        ] },
    ]);
    let played = play(&agent, players.clone());
    assert_eq!(played["missed"], json!([]), "{played}");
    for (name, what) in [("pane", "broke"), ("dice", "activated"), ("dice", "logged")] {
        let events = played["events"].as_array().unwrap();
        let is_it = |event: &&Value| event["name"] == name && event["what"] == what;
        let event = events.iter().find(is_it).unwrap();
        assert_eq!(event["player"], "ben", "{played}");
    }
    assert_eq!(play(&agent, players), played);
}

#[test]
fn pictures_of_one_moment_show_each_player_to_the_other() {
    let agent = vault("players-pictures");
    let shot = |name: &str, player: &str| json!({ "output": name, "player": player, "moves_of": "ben", "after": 1 });
    let input = json!({
        "folder": "game", "map": "maps/vault.map", "renderer": "soft", "quality": "preview",
        "output": "game/end.png", "player": "ben",
        "also": [shot("game/anna.png", "anna"), shot("game/ben.png", "ben")],
        "players": [
            { "name": "anna", "start": { "position": [0, 0, 1.7], "facing": 0 },
              "moves": [{ "seconds": 1 }] },
            { "name": "ben", "start": { "position": [3, 0, 1.7], "facing": 180 },
              "moves": [{ "seconds": 0.5 }, { "to": [3, 7], "facing": 90 }] },
        ],
    });
    let saved = agent.done(&["screenshot", "--input", &input.to_string()]);
    let eyes = |picture: &Value| x(picture).round();
    assert_eq!(eyes(&saved["also"][0]), 0.0, "{saved}");
    assert_eq!(eyes(&saved["also"][1]), 3.0, "{saved}");
    let y = saved["position"][1].as_f64().unwrap();
    assert!((y - 7.0).abs() < 0.1, "{saved}");

    // Without the other one, both pictures are different in the middle.
    let mut alone = input.clone();
    alone["output"] = "game/empty.png".into();
    alone["also"] = json!([
        { "output": "game/anna-alone.png", "player": "anna", "after": 0 },
        { "output": "game/ben-alone.png", "player": "ben", "after": 1 },
    ]);
    alone["players"][1]["joins_after"] = 2.into();
    alone["players"][0]["leaves"] = true.into();
    agent.done(&["screenshot", "--input", &alone.to_string()]);
    let middle = |name: &str| {
        let file = fs::File::open(agent.0.join("game").join(name)).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap();
        let (x, y) = (info.width as usize / 2, info.height as usize / 2 + 60);
        let at = y * info.line_size + x * 3;
        bytes[at..at + 3].to_vec()
    };
    assert_ne!(middle("anna.png"), middle("anna-alone.png"));
    assert_ne!(middle("ben.png"), middle("ben-alone.png"));
}

#[test]
fn pictures_from_players_who_are_not_there_are_refused() {
    let agent = vault("players-no-picture");
    let mut input = input(json!([
        { "name": "anna", "leaves": true, "moves": [{ "seconds": 0.1 }] },
        { "name": "ben", "moves": [{ "seconds": 1 }] },
    ]));
    input["output"] = "game/end.png".into();
    input["renderer"] = "soft".into();
    input["quality"] = "preview".into();
    let (code, error) = agent.json(&["screenshot", "--input", &input.to_string()]);
    assert_eq!(code, 2, "{error}");
    input["player"] = "ben".into();
    input["also"] = json!([
        { "output": "game/gone.png", "player": "anna", "moves_of": "ben", "after": 1 },
    ]);
    let (code, error) = agent.json(&["screenshot", "--input", &input.to_string()]);
    assert_eq!(code, 1, "{error}");
    let text = error.to_string();
    assert!(text.contains("anna is not in the game"), "{text}");
    assert!(!agent.0.join("game/end.png").exists());
}

#[test]
fn plans_that_make_no_sense_are_refused() {
    let agent = vault("players-wrong");
    let with =
        |until: Value| json!([{ "name": "a", "moves": [{ "until": until }] }, { "name": "b" }]);
    let named = |name: &str| json!([{ "name": "a" }, { "name": name }]);
    for (players, field) in [
        (named("A"), "players[1].name"),
        (named(""), "players[1].name"),
        (named(" b"), "players[1].name"),
        (
            json!([{ "name": "a", "joins_after": 1 }]),
            "players[0].joins_after",
        ),
        (
            json!([{ "name": "a", "moves": [{}] }]),
            "players[0].moves[0].seconds",
        ),
        (
            json!([{ "name": "a", "moves": [{ "to": [1, 1], "until": {} }] }]),
            "players[0].moves[0].to",
        ),
        (with(json!({})), "players[0].moves[0].until.entity"),
        (
            with(json!({ "entity": "vault" })),
            "players[0].moves[0].until.is",
        ),
        (
            with(json!({ "player": "b" })),
            "players[0].moves[0].until.at",
        ),
        (
            with(json!({ "player": "a", "finished": 0 })),
            "players[0].moves[0].until.player",
        ),
        (
            with(json!({ "player": "b", "finished": 1 })),
            "players[0].moves[0].until.finished",
        ),
        (
            with(json!({ "player": "b", "finished": 0, "is": "moved" })),
            "players[0].moves[0].until.is",
        ),
        (
            with(json!({ "entity": "vault", "is": "moved", "at": [1, 1] })),
            "players[0].moves[0].until.at",
        ),
    ] {
        let given = input(players);
        let (code, error) = agent.json(&["run-game", "--input", &given.to_string()]);
        assert_eq!(code, 2, "{error}");
        let text = error.to_string();
        assert!(text.contains(&format!("\"{field}\"")), "{given}: {text}");
    }
    let mut both = input(json!([{ "name": "a" }]));
    both["moves"] = json!([{ "seconds": 1 }]);
    let (code, error) = agent.json(&["run-game", "--input", &both.to_string()]);
    assert_eq!(code, 2, "{error}");
}
