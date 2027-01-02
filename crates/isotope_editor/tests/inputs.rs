// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What `run-game` accepts besides where the players go: long games, moves that wait for a
//! place or a value, other maps, the rules of the server and the chat.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;

const FLOOR: &str = "isotope-map 1\nspawn at 0 0 0 facing 0\nspawn at 0 -4 0 facing 0\n\
    box min -9 -9 -1  max 19 9 0  texture tiles\n";

/// A game with a map of these entities. Its players look along x and have a floor.
fn game(test: &str, entities: &str) -> Agent {
    let agent = Agent::new(test);
    agent.create_game();
    map(&agent, "small", entities);
    agent
}

fn map(agent: &Agent, name: &str, entities: &str) {
    let file = agent.0.join(format!("game/maps/{name}.map"));
    fs::write(file, format!("{FLOOR}{entities}")).unwrap();
}

fn script(agent: &Agent, name: &str, text: &str) {
    let scripts = agent.0.join("game/scripts");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(scripts.join(format!("{name}.luau")), text).unwrap();
}

fn input(mut input: Value) -> String {
    input["folder"] = json!("game");
    input["map"] = json!("maps/small.map");
    input.to_string()
}

/// Plays with this input, besides the folder and the map.
fn play(agent: &Agent, given: Value) -> Value {
    agent.done(&["run-game", "--input", &input(given)])
}

/// The field that is wrong about this input.
fn refused(agent: &Agent, given: Value) -> String {
    let (code, error) = agent.json(&["run-game", "--input", &input(given)]);
    assert_eq!(code, 2, "{error}");
    let field = &error["problems"][0]["field"];
    field.as_str().unwrap_or_else(|| panic!("{error}")).into()
}

fn seconds(value: &Value) -> f64 {
    value["seconds"].as_f64().unwrap()
}

/// Counts up once a second, and says so.
const CLOCK: &str = "entity_type(\"clock\", \"Counts the seconds\")\n\
    state(\"count\", 0, \"How many have passed\")\n\
    state(\"word\", \"none\", \"The count as a word\")\n\
    state(\"is_late\", false, \"Whether three have passed\")\n\
    function started(self)\n\tset_timer(self, 1)\nend\n\
    function timer(self)\n\
    \tlocal count = get(self, \"count\") + 1\n\
    \tset(self, \"count\", count)\n\
    \tset(self, \"word\", if count == 2 then \"two\" else \"many\")\n\
    \tset(self, \"is_late\", count >= 3)\n\
    \tset_timer(self, 1)\nend\n";

#[test]
fn a_game_can_be_long_but_not_endless() {
    let agent = game("inputs-long", "entity clock  name clock\n");
    script(&agent, "clock", CLOCK);
    // More moves than before, and one that is longer than a minute was.
    let mut moves = vec![json!({ "seconds": 0.05 }); 150];
    moves.push(
        json!({ "until": { "entity": "clock", "property": "count", "above": 69 },
        "seconds": 90 }),
    );
    let played = play(&agent, json!({ "moves": moves }));
    let after = played["after"].as_array().unwrap();
    // All 151 were played, and the last 100 come back.
    assert_eq!((after.len(), &played["after_left_out"]), (100, &json!(51)));
    assert_eq!(after[99]["happened"], true, "{}", after[99]);

    let long = json!({ "seconds": 600 });
    let field = refused(
        &agent,
        json!({ "moves": [long, long, long, long, long, long, long] }),
    );
    assert_eq!(field, "moves");
    let players = json!([
        { "name": "a", "moves": [{ "seconds": 1 }] },
        { "name": "b", "joins_after": 600, "moves": [long, long, long, long, long, long] },
    ]);
    assert_eq!(
        refused(&agent, json!({ "players": players })),
        "players[1].moves"
    );
    assert_eq!(
        refused(&agent, json!({ "moves": [{ "seconds": 601 }] })),
        "moves[0].seconds"
    );
    let many = vec![json!({ "seconds": 0.01 }); 1001];
    assert_eq!(refused(&agent, json!({ "moves": many })), "moves");
}

#[test]
fn the_only_player_waits_for_values_and_places() {
    let agent = game(
        "inputs-until",
        "entity clock  name clock\n\
         entity door  name gate  move \"0 0 2\"  speed 1  wait 100\n\
         box min 4 -1 0  max 4.4 1 2  texture metal  entity gate\n\
         entity trigger  min \"1 -1 0\"  max \"3 1 2\"  target gate\n",
    );
    script(&agent, "clock", CLOCK);
    let until = |until: Value| json!({ "until": until, "seconds": 5 });
    let played = play(
        &agent,
        json!({ "moves": [
            until(json!({ "entity": "clock", "property": "count", "equals": 1 })),
            until(json!({ "entity": "clock", "property": "word", "equals": "two" })),
            until(json!({ "entity": "clock", "property": "is_late", "equals": true })),
            until(json!({ "entity": "clock", "property": "count", "below": 9 })),
            { "until": { "at": [2, 0], "within": 0.3 }, "forward": 1, "seconds": 5 },
            // The door is 2 m high, and its middle goes up by 2 m.
            until(json!({ "entity": "gate", "at": [4.2, 0, 2.5], "within": 0.1 })),
            until(json!({ "entity": "clock", "is": "logged" })),
        ] }),
    );
    let after = played["after"].as_array().unwrap();
    let happened: Vec<_> = after.iter().map(|after| &after["happened"]).collect();
    assert_eq!(happened, [true, true, true, true, true, true, false]);
    // Each ended when it was so, not before and not much later.
    let x = after[4]["position"][0].as_f64().unwrap();
    assert!((1.7..2.6).contains(&x), "{played}");
    let rested = &played["events"].as_array().unwrap()[..];
    let moved = rested
        .iter()
        .find(|event| event["what"] == "moved")
        .unwrap();
    assert!(seconds(moved) > 3.0, "{played}");
    // Why the last one waited in vain.
    assert_eq!(played["missed"][0]["move"], 6, "{played}");
    assert!(played["missed"][0].get("player").is_none());
    let why = played["missed"][0]["message"].as_str().unwrap();
    assert!(why.contains("clock had not written"), "{why}");

    // A value that never comes says what it was instead.
    let wait = |until: Value| {
        let moves = json!([{ "until": until, "seconds": 0.2 }]);
        let played = play(&agent, json!({ "moves": moves }));
        assert_eq!(played["after"][0]["happened"], false, "{played}");
        played["missed"][0]["message"].as_str().unwrap().to_string()
    };
    let why = wait(json!({ "entity": "clock", "property": "count", "above": 5 }));
    assert_eq!(why, "clock.count was 0 after 0.2 seconds, not above 5");
    let why = wait(json!({ "entity": "clock", "property": "word", "equals": 1 }));
    assert_eq!(why, "clock.word was none after 0.2 seconds, not 1");
    let why = wait(json!({ "entity": "clock", "property": "size", "equals": 1 }));
    assert_eq!(why, "clock has no property size");
    let why = wait(json!({ "entity": "nothing", "at": [1, 1] }));
    assert!(
        why.contains("nothing with shapes had the name nothing"),
        "{why}"
    );
    let why = wait(json!({ "at": [3, 4] }));
    assert_eq!(why, "was at 0 0 0 after 0.2 seconds, 5 m from 3 4");

    // Without anything new, the result is as it was.
    let played = play(&agent, json!({ "moves": [{ "seconds": 0.1 }] }));
    assert!(played.get("missed").is_none() && played.get("maps").is_none());
    let keys: Vec<_> = played["after"][0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["position", "on_ground", "surface"]);
}

#[test]
fn what_belongs_together_in_until_is_checked() {
    let agent = game("inputs-strict", "");
    let field = |until: Value| {
        let moves = json!([{ "until": until }]);
        refused(&agent, json!({ "moves": moves }))
    };
    for (until, name) in [
        (json!({}), "entity"),
        (json!({ "entity": "a" }), "is"),
        (json!({ "property": "count", "equals": 1 }), "entity"),
        (json!({ "entity": "a", "property": "count" }), "equals"),
        (
            json!({ "entity": "a", "property": "count", "above": 1, "below": 3 }),
            "equals",
        ),
        (
            json!({ "entity": "a", "equals": 1, "at": [1, 1] }),
            "equals",
        ),
        (
            json!({ "entity": "a", "is": "moved", "property": "count" }),
            "property",
        ),
        (
            json!({ "entity": "a", "property": "count", "equals": 1, "within": 1 }),
            "within",
        ),
        (
            json!({ "entity": "a", "property": "count", "equals": 1, "from_now": true }),
            "from_now",
        ),
        (json!({ "within": 1 }), "entity"),
        (json!({ "at": [1, 1], "from_now": true }), "from_now"),
        (json!({ "at": [1, 1], "player": "ben" }), "player"),
        (json!({ "at": [1] }), "at"),
    ] {
        assert_eq!(
            field(until.clone()),
            format!("moves[0].until.{name}"),
            "{until}"
        );
    }
    let players = |until: Value| {
        json!({ "players": [
            { "name": "anna", "moves": [{ "until": until }] },
            { "name": "ben" },
        ] })
    };
    let both = json!({ "entity": "a", "player": "ben", "at": [1, 1] });
    assert_eq!(
        refused(&agent, players(both)),
        "players[0].moves[0].until.player"
    );
    let played = play(&agent, players(json!({ "at": [0, 0] })));
    assert_eq!(played["players"][0]["after"][0]["happened"], true);
    let played = play(&agent, players(json!({ "player": "ben", "at": [0, -4] })));
    assert_eq!(played["players"][0]["after"][0]["happened"], true);
}

/// Asks for the next map once, and says on both what it kept.
const EXIT: &str = "entity_type(\"exit\", \"Leads to another map\")\n\
    property(\"to\", \"\", \"The map\")\n\
    function started(self)\n\
    \tshow_text(\"top\", `visit {kept(\"visits\") or 0} {server_rule(\"mode\")}`)\n\
    \tif get(self, \"to\") ~= \"\" then\n\t\tset_timer(self, 1)\n\tend\nend\n\
    function timer(self)\n\
    \tkeep(\"visits\", (kept(\"visits\") or 0) + 1)\n\
    \tchange_map(get(self, \"to\"), \"arrival\")\nend\n";

#[test]
fn a_script_changes_the_map_for_everyone() {
    let agent = game(
        "inputs-maps",
        "entity exit  name way-out  to maps/cellar.map\n",
    );
    map(
        &agent,
        "cellar",
        "entity exit  name stairs\n\
         entity door  name hatch  move \"0 0 2\"  speed 4  wait 100\n\
         box min 4 -1 0  max 4.4 1 2  texture metal  entity hatch\n\
         entity trigger  min \"-1 -1 0\"  max \"1 1 2\"  target hatch\n",
    );
    script(&agent, "exit", EXIT);
    let players = json!([
        { "name": "anna", "start": { "position": [5, 5, 1.7] }, "moves": [
            { "seconds": 0.5 },
            { "until": { "entity": "hatch", "is": "rested" }, "seconds": 5 },
            { "seconds": 0.2 },
        ] },
        { "name": "ben", "start": { "position": [5, -5, 1.7] }, "moves": [{ "seconds": 0.5 }] },
    ]);
    let given = json!({ "players": players, "rules": { "mode": "race" } });
    let played = play(&agent, given.clone());
    assert_eq!(played["map"], "game/maps/small.map");
    let maps = played["maps"].as_array().unwrap();
    assert_eq!(maps.len(), 1, "{played}");
    assert_eq!(maps[0]["map"], "maps/cellar.map");
    assert_eq!(maps[0]["place"], "arrival");
    assert!(maps[0].get("failed").is_none());
    // The script began to wait a little before the first move.
    assert!((seconds(&maps[0]) - 1.0).abs() < 0.1, "{played}");

    // Both are at the player starts of the new map, where one of them opens its door.
    let [anna, ben] = [0, 1].map(|i| &played["players"][i]);
    assert_eq!(played["missed"], json!([]), "{played}");
    assert_eq!(anna["after"].as_array().unwrap().len(), 3);
    assert_eq!(anna["after"][0]["position"][0], 5.0);
    assert_eq!(ben["after"][0]["position"][1], -5.0);
    assert_eq!(anna["after"][2]["position"], json!([0.0, 0.0, 0.0]));
    let places = json!({ "players": players, "places_of": ["hatch", "way-out"] });
    let placed = play(&agent, places);
    assert_eq!(placed["places"][0]["position"], json!([4.2, 0.0, 3.0]));
    assert_eq!(placed["places"][1]["missing"], true);

    // The events go on with the time of the game, and so do the texts, the rules and what
    // scripts keep.
    let events = played["events"].as_array().unwrap();
    let moved = events
        .iter()
        .find(|event| event["what"] == "moved")
        .unwrap();
    assert_eq!(moved["name"], "hatch");
    assert!(seconds(moved) > 0.9 && seconds(moved) < 2.0, "{played}");
    let tops = played["texts"].as_array().unwrap().iter();
    let tops = tops.filter(|text| text["player"] == "anna" && !text["text"].is_null());
    let tops: Vec<_> = tops.map(|text| text["text"].as_str().unwrap()).collect();
    assert_eq!(tops, ["visit 0 race", "visit 1 race"]);
    // Twice the same.
    assert_eq!(play(&agent, given), played);

    // Alone as well. A map that is missing is named once, and the game goes on.
    map(
        &agent,
        "small",
        "entity exit  name way-out  to maps/gone.map\n",
    );
    let played = play(&agent, json!({ "moves": [{ "seconds": 2.5 }] }));
    let maps = played["maps"].as_array().unwrap();
    assert_eq!(maps.len(), 1, "{played}");
    assert_eq!(maps[0]["map"], "maps/gone.map");
    assert!(
        maps[0]["failed"].as_str().unwrap().contains("gone.map"),
        "{played}"
    );
    map(
        &agent,
        "small",
        "entity exit  name way-out  to maps/cellar.map\n",
    );
    let moves = json!([{ "seconds": 0.5 }, { "until": { "entity": "hatch", "is": "moved" } }]);
    let played = play(&agent, json!({ "moves": moves }));
    assert_eq!(played["after"][1]["happened"], true, "{played}");
    assert_eq!(played["after"][1]["position"], json!([0.0, 0.0, 0.0]));
}

/// Says which rules it got.
const RULES: &str = "entity_type(\"referee\", \"Reads the rules\")\n\
    function started(self)\n\
    \tlog(`{server_rule(\"round-minutes\")} {server_rule(\"friendly-fire\")} \
    {server_rule(\"mode\")} {server_rule(\"other\")}`)\nend\n";

#[test]
fn the_rules_of_the_server_can_be_set() {
    let agent = game("inputs-rules", "entity referee  name referee\n");
    script(&agent, "referee", RULES);
    let logged = |played: &Value| played["events"][0]["message"].clone();
    let rules = json!({ "round-minutes": 2.5, "friendly-fire": false, "mode": "race" });
    let played = play(&agent, json!({ "rules": rules }));
    assert_eq!(logged(&played), "2.5 false race nil", "{played}");
    let players = json!([{ "name": "anna" }, { "name": "ben" }]);
    let played = play(&agent, json!({ "players": players, "rules": rules }));
    assert_eq!(logged(&played), "2.5 false race nil", "{played}");
    let played = play(&agent, json!({}));
    assert_eq!(logged(&played), "nil nil nil nil", "{played}");

    // As a server checks them.
    for (rules, field) in [
        (json!({ "Round Minutes": 1 }), "rules.Round Minutes"),
        (json!({ "text": "x".repeat(257) }), "rules.text"),
    ] {
        assert_eq!(refused(&agent, json!({ "rules": rules })), field);
    }
    let (code, _) = agent.json(&[
        "run-game",
        "--input",
        &input(json!({ "rules": { "a": [1] } })),
    ]);
    assert_eq!(code, 2);
}

/// Passes on what players write, and to whom.
const CHAT: &str = "entity_type(\"chat\", \"Passes on what players write\")\n\
    function said(self, player, channel, text)\n\
    \tsend_text(text, player, nil, channel)\nend\n";

#[test]
fn a_move_writes_into_the_chat() {
    let agent = game("inputs-chat", "entity chat\n");
    script(&agent, "chat", CHAT);
    let players = json!([
        { "name": "anna", "moves": [
            { "seconds": 0.5, "say": "open the gate", "channel": "team" },
            { "seconds": 0.5 },
        ] },
        { "name": "ben", "moves": [{ "seconds": 1 }] },
    ]);
    let played = play(&agent, json!({ "players": players }));
    let texts = played["texts"].as_array().unwrap();
    let got: Vec<_> = texts
        .iter()
        .map(|text| text["player"].as_str().unwrap())
        .collect();
    assert_eq!(got.len(), 2, "{played}");
    assert!(got.contains(&"anna") && got.contains(&"ben"));
    for text in texts {
        assert_eq!(text["place"], "chat");
        assert_eq!(text["text"], "open the gate");
        assert_eq!(text["from"], "anna");
        assert_eq!(text["channel"], "team");
    }
    let anna = &played["players"][0]["after"];
    assert_eq!(anna[0]["said"], true);
    assert!(anna[1].get("said").is_none());
    assert_eq!(played["warnings"], json!([]));

    // The server takes one line in a second from someone new, and the player keeps 8 that
    // wait. What is beyond that is not hidden.
    let line = |i: usize| json!({ "seconds": 0.02, "say": format!("line {i}") });
    let mut moves: Vec<_> = (0..12).map(line).collect();
    moves.push(json!({ "seconds": 1.5 }));
    let played = play(&agent, json!({ "moves": moves }));
    let said: Vec<_> = (0..12)
        .map(|i| played["after"][i]["said"].as_bool().unwrap())
        .collect();
    let taken = said.iter().filter(|said| **said).count();
    // The server may have the first one before the ninth is written.
    assert!(said[0] && !said[11] && (8..=9).contains(&taken), "{played}");
    let texts = played["texts"].as_array().unwrap();
    assert_eq!(texts[0]["text"], "line 0");
    assert!(texts[0].get("player").is_none());
    assert!((1..4).contains(&texts.len()), "{played}");
    let warnings = played["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{played}");
    let message = warnings[0]["message"].as_str().unwrap();
    let waiting = taken - texts.len();
    let begins = format!("{waiting} lines that the player wrote");
    assert!(message.starts_with(&begins), "{message}");

    for (planned, field) in [
        (
            json!({ "seconds": 1, "say": "x".repeat(201) }),
            "moves[0].say",
        ),
        (json!({ "seconds": 1, "say": "two\nlines" }), "moves[0].say"),
        (json!({ "seconds": 1, "say": "" }), "moves[0].say"),
        (
            json!({ "seconds": 1, "channel": "team" }),
            "moves[0].channel",
        ),
        (
            json!({ "seconds": 1, "say": "hello", "channel": "My Team" }),
            "moves[0].channel",
        ),
    ] {
        assert_eq!(refused(&agent, json!({ "moves": [planned] })), field);
    }
}
