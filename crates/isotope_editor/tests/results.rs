// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What `run-game` says besides where the players got: texts on their screens, what the use
//! key reached, starts that were moved, lights, chosen events, places of entities and how
//! much of a long game comes back.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;

/// A game with a map of these entities. Its player looks along x and has a floor.
fn game(test: &str, entities: &str) -> Agent {
    let agent = Agent::new(test);
    agent.create_game();
    let map = format!(
        "isotope-map 1\nspawn at 0 0 0 facing 0\nspawn at 0 -4 0 facing 0\n\
         box min -9 -9 -1  max 19 9 0  texture tiles\n{entities}"
    );
    fs::write(agent.0.join("game/maps/small.map"), map).unwrap();
    agent
}

fn script(agent: &Agent, name: &str, text: &str) {
    let scripts = agent.0.join("game/scripts");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(scripts.join(format!("{name}.luau")), text).unwrap();
}

/// Plays with this input, besides the folder and the map.
fn play(agent: &Agent, mut input: Value) -> Value {
    input["folder"] = json!("game");
    input["map"] = json!("maps/small.map");
    agent.done(&["run-game", "--input", &input.to_string()])
}

/// Where each text was, what it said and who got it.
fn texts(played: &Value) -> Vec<(&str, Option<&str>, Option<&str>)> {
    let texts = played["texts"].as_array().unwrap().iter();
    let short = texts.map(|text| {
        (
            text["place"].as_str().unwrap(),
            text["text"].as_str(),
            text["player"].as_str(),
        )
    });
    short.collect()
}

const SIGN: &str = "entity_type(\"sign\", \"Writes on screens\")\n\
    function started(self)\n\tshow_text(\"top\", \"Score 0\")\n\tset_timer(self, 0.5)\nend\n\
    function tick(self)\n\tshow_message(\"Every tick\", 1)\nend\n\
    function timer(self)\n\
    \tshow_message(\"The gate opens\", 2)\n\
    \tshow_message(\"The gate opens\", 2)\n\
    \tshow_text(\"top\", \"Score 1\")\n\
    \tshow_text(\"bottom\", \"Press E\")\n\
    \tshow_text(\"bottom\", nil)\n\
    \tsend_text(\"hello all\", nil, nil, \"team\")\n\
    \tfor _, player in players() do\n\
    \t\tif player_name(player) == \"ben\" then\n\
    \t\t\tshow_message(\"Someone else is driving\", 2, player)\n\
    \t\tend\n\tend\nend\n";

#[test]
fn a_game_says_what_the_server_wrote_on_the_screen() {
    let agent = game("results-texts", "entity sign  name board\n");
    script(&agent, "sign", SIGN);
    let played = play(&agent, json!({ "moves": [{ "seconds": 1.5 }] }));
    // Each once, although one comes at every tick and one twice.
    let mut shown = texts(&played);
    shown.sort();
    let expected = [
        ("chat", Some("hello all"), None),
        ("message", Some("Every tick"), None),
        ("message", Some("The gate opens"), None),
        ("top", Some("Score 0"), None),
        ("top", Some("Score 1"), None),
    ];
    assert_eq!(shown, expected, "{played}");
    assert!(played.get("texts_left_out").is_none(), "{played}");
    let all = played["texts"].as_array().unwrap();
    let find = |text: &str| all.iter().find(|shown| shown["text"] == text).unwrap();
    let seconds = find("The gate opens")["seconds"].as_f64().unwrap();
    assert!((0.45..0.65).contains(&seconds), "{played}");
    assert_eq!(find("hello all")["channel"], "team");
    assert!(find("Score 1").get("channel").is_none());

    let players = json!([
        { "name": "anna", "moves": [{ "seconds": 1.5 }] },
        { "name": "ben" },
    ]);
    let played = play(&agent, json!({ "players": players }));
    let shown = texts(&played);
    let got = |text: &str| -> Vec<&str> {
        let got = shown.iter().filter(|(_, said, _)| *said == Some(text));
        got.map(|(.., player)| player.unwrap()).collect()
    };
    assert_eq!(got("Someone else is driving"), ["ben"], "{played}");
    let mut both = got("Score 1");
    both.sort();
    assert_eq!(both, ["anna", "ben"], "{played}");
}

#[test]
fn texts_that_change_all_the_time_do_not_fill_the_result() {
    let agent = game("results-many-texts", "entity counter  name count\n");
    let counter = "entity_type(\"counter\", \"Counts\")\n\
        function tick(self)\n\tshow_text(\"top\", `Now {time()}`)\nend\n";
    script(&agent, "counter", counter);
    let played = play(&agent, json!({ "moves": [{ "seconds": 2 }] }));
    assert_eq!(played["texts"].as_array().unwrap().len(), 50, "{played}");
    assert!(played["texts_left_out"].as_u64().unwrap() > 5, "{played}");
}

/// A button in front of the player, at the height of the eyes, and a door to the left that
/// the use key does not open.
const KNOB: &str = "\
    entity button  name knob  use true  touch false\n\
    box min 1.2 -0.2 1.4  max 1.4 0.2 1.9  texture metal  entity knob\n\
    entity door  name shut  use false\n\
    box min -0.5 1 0  max 0.5 1.2 3  texture metal  entity shut\n";

#[test]
fn a_move_says_what_the_use_key_reached() {
    let agent = game("results-use", KNOB);
    let moves = json!([
        { "seconds": 0.3, "use": true },
        { "seconds": 0.3, "use": true },
        { "seconds": 0.3 },
        { "seconds": 0.3, "use": true, "facing": 180 },
        { "seconds": 0.3 },
        { "seconds": 0.3, "use": true, "facing": 90 },
    ]);
    let played = play(&agent, json!({ "moves": moves }));
    let after = &played["after"];
    assert_eq!(after[0]["used"], json!({ "reached": "knob" }), "{played}");
    let why = |i: usize| {
        assert_eq!(after[i]["used"]["reached"], Value::Null, "{played}");
        after[i]["used"]["why"].as_str().unwrap()
    };
    assert!(why(1).contains("not pressed again"), "{played}");
    assert!(after[2].get("used").is_none(), "{played}");
    assert!(why(3).contains("looked past knob"), "{played}");
    assert!(why(5).contains("looked at shut"), "{played}");
    assert!(played["start"].get("used").is_none(), "{played}");
    let pressed = |event: &Value| event["what"] == "pressed" && event["name"] == "knob";
    let events = played["events"].as_array().unwrap();
    assert_eq!(events.iter().filter(|event| pressed(event)).count(), 1);

    let far = json!({ "position": [-5, -5, 1.7] });
    let press = json!([{ "seconds": 0.3, "use": true }]);
    let played = play(&agent, json!({ "start": far, "moves": press }));
    let used = &played["after"][0]["used"];
    assert_eq!(used["reached"], Value::Null, "{played}");
    assert!(
        used["why"].as_str().unwrap().contains("within 2 m"),
        "{played}"
    );

    let players = json!([
        { "name": "anna", "moves": [{ "seconds": 0.3, "use": true }] },
        { "name": "ben", "moves": [{ "seconds": 0.3, "use": true }] },
    ]);
    let played = play(&agent, json!({ "players": players }));
    let used = |i: usize| &played["players"][i]["after"][0]["used"];
    assert_eq!(used(0)["reached"], "knob", "{played}");
    assert_eq!(used(1)["reached"], Value::Null, "{played}");
}

#[test]
fn a_game_warns_about_a_start_that_was_moved() {
    let wall = "box min 4 -1 0  max 6 1 3  texture stone\n";
    let agent = game("results-start", wall);
    let start = |position: Value| {
        let moves = json!([{ "seconds": 1.5 }]);
        play(
            &agent,
            json!({ "start": { "position": position }, "moves": moves }),
        )
    };
    let only = |played: &Value| -> String {
        let warnings = played["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{played}");
        assert_eq!(warnings[0]["file"], "game/maps/small.map", "{played}");
        assert!(warnings[0]["fix"].is_string(), "{played}");
        warnings[0]["message"].as_str().unwrap().into()
    };

    let played = start(json!([2, 2, 1.6]));
    assert_eq!(played["warnings"], json!([]), "{played}");
    let feet = &played["start"]["position"];
    assert_eq!((&feet[0], &feet[1]), (&json!(2.0), &json!(2.0)), "{played}");
    assert!(feet[2].as_f64().unwrap() < 0.01, "{played}");

    let played = start(json!([5, 0, 1.7]));
    let message = only(&played);
    assert!(message.contains("no room"), "{message}");
    assert!(message.contains("player start: 0 0 0"), "{message}");
    assert_eq!(played["start"]["position"], json!([0.0, 0.0, 0.0]));

    let played = start(json!([2, 2, 6]));
    let message = only(&played);
    assert!(message.contains("in the air"), "{message}");
    assert!(message.contains("fell to 2 2 0"), "{message}");
    assert_eq!(played["start"]["on_ground"], false, "{played}");

    // Both want the same place, and only the first one gets it.
    let place = json!({ "position": [2, 2, 1.6] });
    let players = json!([
        { "name": "anna", "start": place, "moves": [{ "seconds": 0.2 }] },
        { "name": "ben", "start": place },
    ]);
    let played = play(&agent, json!({ "players": players }));
    let message = only(&played);
    assert!(
        message.starts_with("ben did not begin at start"),
        "{message}"
    );
    assert!(message.contains("someone else"), "{message}");
}

/// A lamp that two plates on the way switch, and one that is dark from the start.
const BULBS: &str = "\
    entity lamp  name bulb\n\
    light at 0 0 2.5  radius 6  entity bulb\n\
    entity lamp  name dim  on false\n\
    light at 4 0 2.5  radius 6  entity dim\n\
    entity trigger  min \"1.5 -1 0\"  max \"2.5 1 2\"  target bulb\n\
    entity trigger  min \"5 -1 0\"  max \"6 1 2\"  target bulb\n";

#[test]
fn a_game_says_which_lights_went_on_and_off() {
    let agent = game("results-lights", BULBS);
    let walk = json!([{ "seconds": 1.2, "forward": 1 }]);
    let chosen = json!({ "what": ["lit", "dark"] });
    let played = play(&agent, json!({ "moves": walk, "events": chosen }));
    let events = played["events"].as_array().unwrap();
    let short: Vec<_> = events
        .iter()
        .map(|event| {
            (
                event["what"].as_str().unwrap(),
                event["name"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(short, [("dark", "bulb"), ("lit", "bulb")], "{played}");
    assert_eq!(events[0]["type"], "lamp");
    assert_eq!(played["events_left_out"], 0);
    // The plates and the lamp that they started are events too.
    assert!(played["event_count"].as_u64().unwrap() > 2, "{played}");

    // Another player waits for the light.
    let players = json!([
        { "name": "anna", "moves": [{ "seconds": 1.2, "forward": 1 }] },
        { "name": "ben", "moves": [{ "until": { "entity": "bulb", "is": "dark" }, "seconds": 5 }] },
    ]);
    let played = play(&agent, json!({ "players": players }));
    assert_eq!(played["missed"], json!([]), "{played}");
    let waited = played["players"][1]["after"][0]["seconds"]
        .as_f64()
        .unwrap();
    assert!(waited < 1.0, "{played}");
}

/// Sixty doors that a pane opens, which the player walks through.
fn doors() -> String {
    let mut entities = String::from("entity breakable  name pane  touch true  target many\n");
    entities += "box min 1.5 -2 0  max 1.6 2 2  texture metal  entity pane\n";
    for number in 0..60 {
        let y = f64::from(number) / 10.0;
        let name = format!("door{number}");
        entities += &format!("entity door  name {name}  move \"0 0 1\"  wait -1\n");
        entities += &format!(
            "box min 5 {y} 0  max 5.1 {} 1  texture metal  entity {name}\n",
            y + 0.1
        );
        entities += &format!("entity relay  name many  target {name}\n");
    }
    entities
}

#[test]
fn an_input_chooses_which_events_come_back() {
    let agent = game("results-chosen", &doors());
    let chosen = |events: Value| {
        let walk = json!([{ "seconds": 2, "forward": 1 }]);
        let played = play(&agent, json!({ "moves": walk, "events": events }));
        // The pane, and what starts, moves and stops.
        assert_eq!(played["event_count"], 1 + 60 * 4, "{played}");
        played
    };
    let short = |played: &Value| -> Vec<(String, String)> {
        let events = played["events"].as_array().unwrap().iter();
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        events
            .map(|event| (text(&event["what"]), text(&event["name"])))
            .collect()
    };

    let played = chosen(json!({}));
    assert_eq!(short(&played).len(), 100);
    assert_eq!(played["events_left_out"], 141);

    let played = chosen(json!({ "of": ["door7"], "what": ["moved", "rested"] }));
    let expected = [("moved", "door7"), ("rested", "door7")];
    let expected = expected.map(|(what, name)| (what.to_string(), name.to_string()));
    assert_eq!(short(&played), expected, "{played}");
    assert_eq!(played["events_left_out"], 0);

    // All of a type, and more than usual.
    let played = chosen(json!({ "of": ["door", "pane"], "limit": 1000 }));
    assert_eq!(short(&played).len(), 1 + 60 * 3, "{played}");
    assert_eq!(played["events_left_out"], 0);

    let played = chosen(json!({ "limit": 5, "newest": true }));
    let last = short(&played);
    assert_eq!(last.len(), 5, "{played}");
    assert!(last.iter().all(|(what, _)| what == "rested"), "{played}");
    assert_eq!(played["events_left_out"], 236);
    let played = chosen(json!({ "limit": 0 }));
    assert_eq!(played["events"], json!([]));
    assert_eq!(played["events_left_out"], 241);

    for wrong in [
        json!({ "limit": 1001 }),
        json!({ "what": ["exploded"] }),
        json!({ "of": vec!["door"; 33] }),
    ] {
        let input = json!({ "folder": "game", "map": "maps/small.map", "events": wrong });
        let (code, answer) = agent.json(&["run-game", "--input", &input.to_string()]);
        assert_ne!(code, 0, "{answer}");
    }
}

/// A door that opens at once, a cart on rails that runs by itself, a fan and a lamp.
const THINGS: &str = "\
    entity door  name hall  move \"0 0 2\"  speed 4  wait -1\n\
    box min 5 -1 0  max 5.2 1 2  texture metal  entity hall\n\
    entity trigger  min \"-1 -1 0\"  max \"1 1 2\"  target hall\n\
    path rail  at 0 5 0  at 12 5 0\n\
    entity train  name cart  path rail  runs true  speed 2\n\
    box min 0 4.5 0  max 2 5.5 0.2  texture metal  entity cart\n\
    entity rotor  name fan  speed 90\n\
    box min -4 -4.1 2  max -2 -3.9 2.2  texture metal  entity fan\n\
    entity lamp  name bulb\n";

#[test]
fn a_game_says_where_entities_are_at_the_end() {
    let agent = game("results-places", THINGS);
    let moves = json!([{ "seconds": 2 }]);
    let played = play(&agent, json!({ "moves": moves }));
    assert!(played.get("places").is_none(), "{played}");

    let names = json!(["hall", "cart", "fan", "bulb", "nobody"]);
    let played = play(&agent, json!({ "moves": moves, "places_of": names }));
    let places = played["places"].as_array().unwrap();
    let [hall, cart, fan, bulb, nobody] = &places[..] else {
        panic!("{played}");
    };
    assert_eq!(hall["name"], "hall");
    assert_eq!(hall["position"], json!([5.1, 0.0, 3.0]), "{played}");
    assert!(
        hall.get("turn").is_none() && hall.get("path").is_none(),
        "{played}"
    );

    assert_eq!(cart["path"], "rail", "{played}");
    let distance = cart["distance"].as_f64().unwrap();
    assert!((2.0..5.0).contains(&distance), "{played}");
    let x = cart["position"][0].as_f64().unwrap();
    assert!((x - distance).abs() < 0.05, "{played}");

    // A quarter of a turn each second, once it has begun.
    let turn = fan["turn"].as_f64().unwrap();
    assert!((150.0..=180.0).contains(&turn.abs()), "{played}");

    assert_eq!(bulb, &json!({ "name": "bulb", "position": null }));
    assert_eq!(
        nobody,
        &json!({ "name": "nobody", "missing": true, "position": null })
    );

    let many = json!(vec!["hall"; 33]);
    let input = json!({ "folder": "game", "map": "maps/small.map", "places_of": many });
    let (code, answer) = agent.json(&["run-game", "--input", &input.to_string()]);
    assert_ne!(code, 0, "{answer}");
}

#[test]
fn a_long_game_does_not_fill_the_result() {
    let agent = game("results-bounds", KNOB);
    let short = json!([{ "seconds": 0.1 }, { "seconds": 0.1, "forward": 1 }]);
    let played = play(&agent, json!({ "moves": short }));
    assert_eq!(played["after"].as_array().unwrap().len(), 2, "{played}");
    assert!(played.get("after_left_out").is_none(), "{played}");
    assert!(played.get("missed_left_out").is_none(), "{played}");

    // The last 100 moves, so that the end of the game is there.
    let step = |i: usize| json!({ "seconds": 0.02, "forward": i / 129 });
    let long = json!((0..130).map(step).collect::<Vec<_>>());
    let played = play(&agent, json!({ "moves": long }));
    let after = played["after"].as_array().unwrap();
    assert_eq!((after.len(), &played["after_left_out"]), (100, &json!(30)));
    let x = |standing: &Value| standing["position"][0].as_f64().unwrap();
    assert_eq!(x(&after[98]), x(&played["start"]), "{played}");
    assert!(x(&after[99]) > x(&after[98]), "{played}");

    let players = json!([{ "name": "anna", "moves": long }, { "name": "ben", "moves": short }]);
    let played = play(&agent, json!({ "players": players }));
    let [anna, ben] = &played["players"].as_array().unwrap()[..] else {
        panic!("{played}");
    };
    assert_eq!(anna["after"].as_array().unwrap().len(), 100, "{played}");
    assert_eq!(anna["after_left_out"], 30, "{played}");
    assert!(ben.get("after_left_out").is_none(), "{played}");

    // The first 50 moves that missed, each with a short message.
    let until = json!({ "entity": "shut", "property": "speed", "above": 1e308 });
    let waits = json!(vec![json!({ "seconds": 0.02, "until": until }); 60]);
    let played = play(&agent, json!({ "moves": waits }));
    let missed = played["missed"].as_array().unwrap();
    assert_eq!((missed.len(), &played["missed_left_out"]), (50, &json!(10)));
    assert_eq!(missed[49]["move"], 49, "{played}");
    let message = missed[0]["message"].as_str().unwrap();
    assert!(message.ends_with("not above 1.000e308"), "{message}");

    let text = "long ".repeat(200);
    let until = json!({ "entity": "shut", "property": "speed", "equals": text });
    let waits = json!([{ "seconds": 0.02, "until": until }]);
    let played = play(&agent, json!({ "moves": waits }));
    let message = played["missed"][0]["message"].as_str().unwrap();
    assert_eq!(message.chars().count(), 300, "{message}");
}
