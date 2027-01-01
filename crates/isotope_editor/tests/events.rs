// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What `run-game` says about the entities of a map.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;

/// Runs a map with these entities, whose player looks along x and has a floor.
fn play(agent: &Agent, entities: &str, moves: Value) -> Value {
    let map = format!(
        "isotope-map 1\nspawn at 0 0 0 facing 0\nbox min -9 -9 -1  max 9 9 0  texture tiles\n{entities}"
    );
    fs::write(agent.0.join("game/maps/small.map"), map).unwrap();
    let input = json!({ "folder": "game", "map": "maps/small.map", "moves": moves });
    let played = agent.done(&["run-game", "--input", &input.to_string()]);
    let events = played["events"].as_array().unwrap();
    let times: Vec<_> = events
        .iter()
        .map(|event| event["seconds"].as_f64().unwrap())
        .collect();
    assert!(times.is_sorted(), "{played}");
    played
}

/// What happened, to whom and on which line.
fn short(played: &Value) -> Vec<(&str, &str, u64)> {
    let events = played["events"].as_array().unwrap().iter();
    let short = events.map(|event| {
        let text = |name: &str| event[name].as_str().unwrap_or_default();
        (
            text("what"),
            text("name"),
            event["line"].as_u64().unwrap_or(0),
        )
    });
    short.collect()
}

#[test]
fn a_game_says_what_doors_and_glass_did() {
    let agent = Agent::new("events");
    agent.create_game();
    // The first entity is left out, and the numbers of the others still fit.
    let entities = "\
        entity unheard-of  name odd\n\
        entity door  name hall  move \"0 0 2\"  speed 4  wait -1\n\
        box min 5 -1 0  max 5.2 1 2  texture metal  entity hall\n\
        entity breakable  name pane  touch true  target hall\n\
        box min 1.5 -2 0  max 1.6 2 2  texture metal  entity pane\n\
        entity door  name still\n\
        box min -5 -1 0  max -4.8 1 2  texture metal  entity still\n";
    let walk = json!([{ "seconds": 1, "forward": 1 }, { "seconds": 1 }]);
    let played = play(&agent, entities, walk.clone());
    let expected = [
        ("broke", "pane", 7),
        ("activated", "hall", 5),
        ("moved", "hall", 5),
        ("rested", "hall", 5),
    ];
    let mut happened = short(&played);
    // Both are in the same tick.
    happened[..2].sort_by_key(|(what, ..)| *what != "broke");
    assert_eq!(happened, expected, "{played}");
    assert_eq!(played["event_count"], 4);
    assert_eq!(played["warnings"], json!([]));
    let events = &played["events"];
    assert_eq!(events[3]["offset"], json!([0.0, 0.0, 2.0]));
    assert_eq!(events[3]["type"], "door");
    let seconds = |i: usize| events[i]["seconds"].as_f64().unwrap();
    let way = seconds(3) - seconds(2);
    assert!((0.4..0.6).contains(&way), "{played}");
    assert_eq!(play(&agent, entities, walk), played);

    // It has just arrived when the game ends.
    let walk = json!([{ "seconds": seconds(3) + 0.05, "forward": 1 }]);
    assert_eq!(short(&play(&agent, entities, walk)).len(), 4);
    // It is still on its way.
    let walk = json!([{ "seconds": seconds(2) + 0.2, "forward": 1 }]);
    assert_eq!(short(&play(&agent, entities, walk)).len(), 3);
}

#[test]
fn a_game_says_which_scripts_fail() {
    let agent = Agent::new("failing");
    agent.create_game();
    let scripts = agent.0.join("game/scripts");
    fs::create_dir_all(&scripts).unwrap();
    let bad = "entity_type(\"bad\", \"Fails\")\nfunction tick(self)\n\tif time() > 1 then\n\t\tset_timer(self, \"soon\")\n\tend\nend\n";
    fs::write(scripts.join("bad.luau"), bad).unwrap();
    let endless = "entity_type(\"endless\", \"Never ends\")\nfunction started(self)\n\twhile true do end\nend\n";
    fs::write(scripts.join("endless.luau"), endless).unwrap();
    fs::write(scripts.join("broken.luau"), "\nentity_type(3)\n").unwrap();
    let entities = "entity bad  name one\nentity endless  name two\n";
    let played = play(&agent, entities, json!([{ "seconds": 2 }]));
    let warnings = played["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{played}");
    assert_eq!(warnings[0]["file"], "game/scripts/broken.luau");
    assert_eq!(warnings[0]["line"], 2);

    let events = played["events"].as_array().unwrap();
    let of = |name: &str| -> Vec<&Value> {
        events
            .iter()
            .filter(|event| event["name"] == name)
            .collect()
    };
    // Once, although it fails at every tick.
    let one = of("one");
    assert_eq!(one.len(), 1, "{played}");
    assert_eq!(
        (&one[0]["what"], &one[0]["line"]),
        (&json!("failed"), &json!(4))
    );
    let message = one[0]["message"].as_str().unwrap();
    assert!(message.contains("scripts/bad.luau:4"), "{message}");
    let two = of("two");
    let message = two[0]["message"].as_str().unwrap();
    assert!(message.contains("too long"), "{message}");
}

#[test]
fn only_the_first_hundred_events_are_listed() {
    let agent = Agent::new("many-events");
    agent.create_game();
    let mut entities = String::from("entity breakable  name pane  touch true  target many\n");
    entities += "box min 1.5 -2 0  max 1.6 2 2  texture metal  entity pane\n";
    for y in 0..60 {
        let y = f64::from(y) / 10.0;
        let name = format!("door{}", (y * 10.0) as u32);
        entities += &format!("entity door  name {name}  move \"0 0 1\"  wait -1\n");
        entities += &format!(
            "box min 5 {y} 0  max 5.1 {} 1  texture metal  entity {name}\n",
            y + 0.1
        );
        entities += &format!("entity relay  name many  target {name}\n");
    }
    let played = play(&agent, &entities, json!([{ "seconds": 2, "forward": 1 }]));
    assert_eq!(played["events"].as_array().unwrap().len(), 100);
    // The pane, and what starts, moves and stops.
    assert_eq!(played["event_count"], 1 + 60 * 4);
}

#[test]
fn a_game_says_what_scripts_removed_and_wrote() {
    let agent = Agent::new("removing");
    agent.create_game();
    let scripts = agent.0.join("game/scripts");
    fs::create_dir_all(&scripts).unwrap();
    let relic = "entity_type(\"relic\", \"Goes when touched\")\nneeds_shapes()\n\
        function touched(self)\n\tlog(\"taken\")\n\tremove(self)\nend\n";
    fs::write(scripts.join("relic.luau"), relic).unwrap();
    // What it makes has no shapes and goes half a second later.
    let maker = "entity_type(\"maker\", \"Makes another\")\n\
        state(\"made\", nil :: Entity?, \"What it made\")\n\
        function started(self)\n\tlog(\"begins\")\n\tset(self, \"made\", create(\"relay\"))\n\
        \tset_timer(self, 0.5)\nend\n\
        function timer(self)\n\tremove(get(self, \"made\"))\nend\n";
    fs::write(scripts.join("maker.luau"), maker).unwrap();
    let entities = "\
        entity relic  name ring\n\
        box min 1.5 -1 0  max 1.7 1 2  texture metal  entity ring\n\
        entity maker  name maker\n\
        entity breakable  name pane  touch true\n\
        box min 3 -2 0  max 3.1 2 2  texture metal  entity pane\n";
    let walk = json!([{ "seconds": 1.5, "forward": 1 }]);
    let played = play(&agent, entities, walk);
    let events = played["events"].as_array().unwrap();
    let of = |name: &str, type_name: &str| -> Vec<_> {
        let of =
            |event: &&Value| event["name"].as_str() == Some(name) || event["type"] == type_name;
        let events = events.iter().filter(of);
        events
            .map(|event| (event["what"].as_str().unwrap(), event["message"].as_str()))
            .collect()
    };
    let mut ring = of("ring", "relic");
    // Both are in the same tick.
    ring.sort();
    assert_eq!(
        ring,
        [("logged", Some("taken")), ("removed", None)],
        "{played}"
    );
    assert_eq!(
        of("maker", "maker"),
        [("logged", Some("begins"))],
        "{played}"
    );
    assert_eq!(events[0]["message"], "begins", "{played}");
    assert_eq!(events[0]["seconds"], 0.0);
    assert_eq!(of("none", "relay"), [("removed", None)], "{played}");
    // It is gone too, but that it broke says so.
    assert_eq!(of("pane", "breakable"), [("broke", None)], "{played}");
}

#[test]
fn scripts_that_write_all_the_time_leave_room_for_the_rest() {
    let agent = Agent::new("writing");
    agent.create_game();
    let scripts = agent.0.join("game/scripts");
    fs::create_dir_all(&scripts).unwrap();
    let noisy = "entity_type(\"noisy\", \"Writes at every tick\")\n\
        function tick(self)\n\tlog(name(self))\nend\n";
    fs::write(scripts.join("noisy.luau"), noisy).unwrap();
    let late = "entity_type(\"late\", \"Goes after a second\")\n\
        function started(self)\n\tset_timer(self, 1)\nend\n\
        function timer(self)\n\tremove(self)\nend\n";
    fs::write(scripts.join("late.luau"), late).unwrap();
    let logged = |played: &Value, name: &str| {
        let events = short(played).into_iter();
        events
            .filter(|(what, of, _)| *what == "logged" && of.starts_with(name))
            .count()
    };

    let entities = "entity noisy  name one\nentity late  name late\n";
    let played = play(&agent, entities, json!([{ "seconds": 2 }]));
    assert_eq!(logged(&played, "one"), 10, "{played}");
    assert!(short(&played).contains(&("removed", "late", 5)), "{played}");
    assert!(played["event_count"].as_u64().unwrap() > 60, "{played}");

    let mut entities = String::from("entity late  name late\n");
    for i in 0..20 {
        entities += &format!("entity noisy  name many{i}\n");
    }
    let played = play(&agent, &entities, json!([{ "seconds": 2 }]));
    assert_eq!(logged(&played, "many"), 50, "{played}");
    assert!(short(&played).contains(&("removed", "late", 4)), "{played}");
}
