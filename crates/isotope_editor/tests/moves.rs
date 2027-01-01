// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Moves of `run-game` and `measure-game` that go to a place.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;

/// A project whose map has a floor, and a player in its middle who looks along x.
fn game(test: &str, more: &str) -> Agent {
    let agent = Agent::new(test);
    agent.create_game();
    let map = format!(
        "isotope-map 1\nspawn at 0 0 0 facing 0\nbox min -20 -20 -1  max 20 20 0  texture tiles\n{more}"
    );
    fs::write(agent.0.join("game/maps/small.map"), map).unwrap();
    agent
}

fn input(moves: Value) -> String {
    json!({ "folder": "game", "map": "maps/small.map", "moves": moves }).to_string()
}

/// Where the player was after each move, and whether that was the place to go to.
fn play(agent: &Agent, moves: Value) -> Vec<([f64; 2], Option<bool>)> {
    let played = agent.done(&["run-game", "--input", &input(moves)]);
    let after = played["after"].as_array().unwrap().iter();
    let after = after.map(|place| {
        let at = [0, 1].map(|i| place["position"][i].as_f64().unwrap());
        (at, place["reached"].as_bool())
    });
    after.collect()
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[test]
fn a_player_walks_to_places_and_stands_there() {
    let agent = game("moves-to", "");
    let moves = [
        (json!({ "to": [4, 2] }), [4.0, 2.0]),
        (json!({ "to": [4, -8.5], "facing": 130 }), [4.0, -8.5]),
        (json!({ "to": [4.3, -8.5] }), [4.3, -8.5]),
        (json!({ "to": [4.3, -8.5], "pitch": 30 }), [4.3, -8.5]),
        (json!({ "to": [-3, -3], "jump": true }), [-3.0, -3.0]),
        (json!({ "to": [-3, 1], "duck": true }), [-3.0, 1.0]),
    ];
    let given = moves.iter().map(|(held, _)| held.clone()).collect();
    let after = play(&agent, given);
    for ((held, to), (at, reached)) in moves.iter().zip(&after) {
        assert!(distance(*at, *to) < 0.1, "{held}: {at:?}");
        assert_eq!(*reached, Some(true), "{held}");
    }

    // They really stand, also if they ran the other way before.
    let run = json!({ "seconds": 1, "forward": 1 });
    let after = play(
        &agent,
        json!([run, { "to": [5, 5] }, { "seconds": 1 }, run]),
    );
    assert!(distance(after[1].0, [5.0, 5.0]) < 0.1, "{after:?}");
    assert!(distance(after[1].0, after[2].0) < 0.02, "{after:?}");
    let reached: Vec<_> = after.iter().map(|(_, reached)| *reached).collect();
    assert_eq!(reached, [None, Some(true), None, None]);
}

#[test]
fn a_move_that_something_stops_ends_after_its_time() {
    let wall = "box min 3 -20 0  max 4 20 3  texture tiles";
    let agent = game("moves-wall", wall);
    let after = play(
        &agent,
        json!([{ "to": [6, 0], "seconds": 2 }, { "to": [0, 0] }]),
    );
    let (at, reached) = after[0];
    assert!(distance(at, [2.6, 0.0]) < 0.05, "{after:?}");
    assert_eq!(reached, Some(false));
    assert_eq!(after[1].1, Some(true), "{after:?}");

    // Too short for the way.
    let after = play(&agent, json!([{ "to": [-15, 0], "seconds": 0.5 }]));
    assert_eq!(after[0].1, Some(false), "{after:?}");
}

#[test]
fn water_ladders_and_belts_do_not_stop_a_game() {
    let agent = game(
        "moves-odd",
        "water min 2 -3 0  max 8 3 3  texture water\n\
         box min 0 8 0  max 1 9 4  texture tiles\nladder min 0 7.8 0  max 1 8 4  facing -90\n\
         force min -10 -3 0  max -2 3 1  carry 0 2 0",
    );
    let places = json!([{ "to": [5, 0] }, { "to": [0.5, 7.5] }, { "to": [-5, 0] }]);
    let after = play(&agent, places);
    assert_eq!(after[0].1, Some(true), "{after:?}");
    assert_eq!(after.len(), 3);
}

#[test]
fn measure_game_walks_to_a_place_and_goes_on_at_once() {
    let agent = game("moves-measure", "");
    let mut input: Value = serde_json::from_str(&input(json!([{ "to": [4, 2] }]))).unwrap();
    input["renderer"] = "soft".into();
    input["size"] = json!([100, 100]);
    let measured = agent.done(&["measure-game", "--input", &input.to_string()]);
    // 4.5 metres at 8 metres a second, and a little to speed up and brake.
    let frames = measured["frames"].as_u64().unwrap();
    assert!((34..120).contains(&frames), "{frames}");
}

#[test]
fn moves_that_make_no_sense_are_refused() {
    let agent = game("moves-wrong", "");
    let still = json!({ "seconds": 0.1 });
    for (held, field) in [
        (json!({ "to": [1, 1], "forward": 1 }), "moves[2].to"),
        (json!({ "to": [1, 1], "side": -0.5 }), "moves[2].to"),
        (json!({ "to": [1, 1001] }), "moves[2].to[1]"),
        (json!({ "to": [-1e300, 1] }), "moves[2].to[0]"),
        (json!({ "to": [1] }), "moves[2].to"),
        (json!({ "forward": 1 }), "moves[2].seconds"),
    ] {
        let moves = input(json!([still, still, held]));
        let (code, error) = agent.json(&["run-game", "--input", &moves]);
        assert_eq!(code, 2, "{error}");
        let text = error.to_string();
        assert!(text.contains(&format!("\"{field}\"")), "{held}: {text}");
    }
}
