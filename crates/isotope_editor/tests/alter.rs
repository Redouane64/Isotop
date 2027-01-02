// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes things of tiny maps by their names, as a coding agent would.

mod agent;

use agent::Agent;
use glam::Vec3;
use serde_json::{Value, json};
use shape_tools::change::{Axes, Change, changed};
use std::collections::BTreeSet;
use std::fs;
use world::EntityTypes;

const MAP: &str = "isotope-map 1
spawn at 0 0 0  facing 0
box min -9 -9 -1  max 9 9 0  texture tiles
# The way out.
entity door  name hall  move \"0 0 2\"  speed 4  wait -1  # slow
box min 4 -0.5 0  max 4.2 0.5 2  texture metal  entity hall  # panel
entity button  name bell  # rings
box min 1.5 -1 0.5  max 1.7 1 1.5  texture metal  entity bell
light at 0 0 3  radius 8
box min -5 -5 0  max -1 -1 3  texture crate
";

struct Game {
    agent: Agent,
}

impl Game {
    fn new(test: &str) -> Self {
        let agent = Agent::new(test);
        agent.create_game();
        let game = Self { agent };
        game.write(MAP);
        game
    }

    fn write(&self, text: &str) {
        fs::write(self.agent.0.join("game/maps/small.map"), text).unwrap();
    }

    fn text(&self) -> String {
        fs::read_to_string(self.agent.0.join("game/maps/small.map")).unwrap()
    }

    fn call(&self, command: &str, mut input: Value) -> (i32, Value) {
        input["folder"] = json!("game");
        input["map"] = json!("maps/small.map");
        self.agent.json(&[command, "--input", &input.to_string()])
    }

    fn done(&self, command: &str, input: Value) -> Value {
        let (code, value) = self.call(command, input);
        assert_eq!(code, 0, "{value}");
        value
    }

    /// The map after these steps, from the one at the top.
    fn after(&self, steps: Value) -> String {
        self.write(MAP);
        self.done("change-things", json!({ "steps": steps }));
        self.text()
    }

    /// The message and the fix of an error, which leaves the map alone.
    fn refused(&self, steps: Value) -> (String, String) {
        self.write(MAP);
        let (code, error) = self.call("change-things", json!({ "steps": steps }));
        assert_ne!(code, 0, "{steps}: {error}");
        assert_eq!(self.text(), MAP, "{steps}");
        let text = |name: &str| error[name].as_str().unwrap_or_default().to_owned();
        (text("message"), text("fix"))
    }
}

/// The map with other text on some lines.
fn with(lines: &[(usize, &str)]) -> String {
    let mut all: Vec<&str> = MAP.lines().collect();
    for (line, text) in lines {
        all[line - 1] = text;
    }
    all.join("\n") + "\n"
}

#[test]
fn an_agent_widens_paints_and_links_a_door_by_name_and_sees_it_open() {
    let game = Game::new("named-door");
    let walk = json!({ "moves": [{ "seconds": 1, "forward": 1 }, { "seconds": 1 }] });
    let opened = |played: &Value| {
        let events = played["events"].as_array().unwrap().iter();
        let hall = events.filter(|event| event["name"] == "hall");
        let what: Vec<_> = hall
            .map(|e| e["what"].as_str().unwrap().to_owned())
            .collect();
        what
    };
    let before = game.done("run-game", walk.clone());
    assert!(opened(&before).is_empty(), "{before}");

    let changed = game.done(
        "change-things",
        json!({ "steps": [
            { "names": ["hall"], "grow": [0, 0.5, 0] },
            { "names": ["hall"], "side": "-x", "set": { "texture": "crate" } },
            { "names": ["bell"], "link": { "to": "hall" } },
        ] }),
    );
    assert_eq!(changed["written"], true);
    assert_eq!(changed["warnings"], json!([]));
    let expected = with(&[
        (
            6,
            "box min 4 -0.75 0  max 4.2 0.75 2  texture metal  entity hall  on -x crate  # panel",
        ),
        (7, "entity button  name bell  target hall  # rings"),
    ]);
    assert_eq!(game.text(), expected);

    let played = game.done("run-game", walk);
    assert_eq!(
        opened(&played),
        ["activated", "moved", "rested"],
        "{played}"
    );
    let events = played["events"].as_array().unwrap().iter();
    let mut moved = events.filter(|event| event["what"] == "moved");
    assert_eq!(moved.next().unwrap()["line"], 5);

    // All of it is one change.
    let undone = game.done("undo-map", json!({}));
    assert_eq!((&undone["can_undo"], game.text()), (&json!(0), MAP.into()));
}

#[test]
fn moving_turning_and_scaling_give_the_same_map_as_the_tools() {
    let game = Game::new("same-map");
    let map = map_text::parse(MAP.as_bytes()).unwrap();
    let types = EntityTypes::default();
    let turn = |degrees| Change::Rotate {
        axis: Vec3::Z,
        degrees,
    };
    let scale = |by| Change::Scale {
        by,
        axes: Axes::World,
    };
    let middle = Vec3::new(4.1, 0.0, 1.0);
    for (lines, step, change, around) in [
        (
            &[5, 6][..],
            json!({ "names": ["hall"], "move": [1, -2, 0.25] }),
            Change::Move(Vec3::new(1.0, -2.0, 0.25)),
            Vec3::ZERO,
        ),
        (
            &[5, 6],
            json!({ "names": ["hall"], "rotate": { "axis": "z", "degrees": 30 } }),
            turn(30.0),
            middle,
        ),
        (
            &[5, 6],
            json!({ "names": ["hall"], "scale": [1, 3, 1], "around": [0, 1, 0] }),
            scale(Vec3::new(1.0, 3.0, 1.0)),
            Vec3::Y,
        ),
        (
            &[9],
            json!({ "lines": [9], "scale": 1.5 }),
            scale(Vec3::splat(1.5)),
            Vec3::new(0.0, 0.0, 3.0),
        ),
        (
            &[10],
            json!({ "lines": [10], "resize": [2, null, 6], "keep": ["+x", "-z"] }),
            scale(Vec3::new(0.5, 1.0, 2.0)),
            Vec3::new(-1.0, -3.0, 0.0),
        ),
    ] {
        let lines: BTreeSet<usize> = lines.iter().copied().collect();
        let new = changed(&lines, (&map, MAP), &types, &change, around).unwrap();
        assert!(!new.is_empty());
        let new: Vec<_> = new.iter().map(|(line, text)| (*line, &**text)).collect();
        game.write(MAP);
        let read = game.done("read-map", json!({}));
        let input = json!({ "revision": read["revision"], "steps": [step] });
        game.done("change-things", input);
        assert_eq!(game.text(), with(&new), "{step}");
    }
}

#[test]
fn a_turned_shape_gets_its_size_along_its_own_axes() {
    let game = Game::new("own-axes");
    let map = MAP.to_owned() + "box min 0 4 0  max 2 5 1  turn 90  texture tiles\n";
    game.write(&map);
    let read = game.done("read-map", json!({}));
    let step = json!({ "lines": [11], "axes": "own", "resize": [4, null, null], "keep": ["-x"] });
    let input = json!({ "revision": read["revision"], "steps": [step] });
    game.done("change-things", input);
    // It lies along y and starts at 3.5 there, so it goes on to 7.5.
    let expected = map.replace("min 0 4 0  max 2 5 1", "min -1 5 0  max 3 6 1");
    assert_eq!(game.text(), expected);
}

#[test]
fn values_go_to_the_entity_or_its_shapes() {
    let game = Game::new("values");
    let steps = json!([{ "names": ["hall"], "set": {
        "speed": 2.5, "wait": null, "move": [0, 0, 3], "use": true, "texture": "crate"
    } }]);
    let expected = with(&[
        (
            5,
            "entity door  name hall  move \"0 0 3\"  speed 2.5  use true  # slow",
        ),
        (
            6,
            "box min 4 -0.5 0  max 4.2 0.5 2  texture crate  entity hall  # panel",
        ),
    ]);
    assert_eq!(game.after(steps), expected);
}

#[test]
fn a_new_name_reaches_the_shapes_and_links() {
    let game = Game::new("new-name");
    let steps = json!([
        { "names": ["bell"], "link": { "to": "hall" } },
        { "names": ["hall"], "set": { "name": "gate", "speed": 1 } },
    ]);
    let expected = with(&[
        (
            5,
            "entity door  name gate  move \"0 0 2\"  speed 1  wait -1  # slow",
        ),
        (
            6,
            "box min 4 -0.5 0  max 4.2 0.5 2  texture metal  entity gate  # panel",
        ),
        (7, "entity button  name bell  target gate  # rings"),
    ]);
    assert_eq!(game.after(steps.clone()), expected);

    // Links are separated by spaces.
    let spaced = json!({ "names": ["hall"], "set": { "name": "big gate" } });
    let expected = MAP
        .replace("name hall", "name \"big gate\"")
        .replace("entity hall", "entity \"big gate\"");
    assert_eq!(game.after(json!([spaced])), expected);
    let error = game.refused(json!([steps[0], spaced]));
    assert!(error.0.contains("big gate"), "{error:?}");
}

#[test]
fn lights_go_with_the_entity_that_switches_them() {
    let game = Game::new("lamps");
    let add = json!({ "add": [
        "entity lamp name lamps",
        { "kind": "light", "values": { "at": [1, 1, 2], "radius": 4, "entity": "lamps" } },
    ] });
    let light = "light  at 1 1 2  radius 4  entity";
    let made = game.after(json!([
        add,
        { "names": ["lamps"], "set": { "name": "big lamp", "radius": 5 } },
        { "names": ["big lamp"], "copy": { "by": [1, 0, 0] } },
        { "names": ["hall"], "set": { "shadow": true } },
        { "names": ["hall"], "side": "+x", "set": { "texture": "crate" } },
    ]));
    let light = light.replace("radius 4", "radius 5");
    let copy = light.replace("at 1", "at 2");
    let added = format!(
        "entity lamp name \"big lamp\"\n{light} \"big lamp\"\n\
         entity lamp name \"big lamp-2\"\n{copy} \"big lamp-2\"\n"
    );
    assert!(made.ends_with(&added), "{made}");
    assert!(made.contains("entity hall  shadow  on +x crate"), "{made}");
    // No light is left that names nothing.
    assert_eq!(
        game.after(json!([add, { "names": ["lamps"], "delete": true }])),
        MAP
    );
}

#[test]
fn a_shape_becomes_unseen_and_seen_again_and_still_stops_players() {
    let game = Game::new("unseen");
    let walk = || {
        let walk = json!({ "moves": [{ "seconds": 2, "forward": 1 }] });
        game.done("run-game", walk)["after"].take()
    };
    let usual = walk();
    let steps = |unseen: bool| {
        let read = game.done("read-map", json!({}));
        let steps = json!([
            { "names": ["bell"], "set": { "unseen": unseen } },
            { "lines": [10], "set": { "unseen": unseen } },
        ]);
        json!({ "revision": read["revision"], "steps": steps })
    };
    game.done("change-things", steps(true));
    let made = game.text();
    let panel = "box min 1.5 -1 0.5  max 1.7 1 1.5  texture metal  entity bell  unseen";
    let unseen = with(&[
        (8, panel),
        (10, "box min -5 -5 0  max -1 -1 3  texture crate  unseen"),
    ]);
    assert_eq!(made, unseen);
    game.done("compile-map", json!({}));
    let hits = game.done(
        "find-in-map",
        json!({ "from": [-8, -3, 1], "direction": [1, 0, 0] }),
    );
    let hit = &hits["hits"][0];
    assert_eq!((&hit["line"], &hit["distance"]), (&json!(10), &json!(3.0)));
    assert_eq!(
        (&hit["is_solid"], &hit["is_unseen"]),
        (&json!(true), &json!(true))
    );
    let inside = game.done("find-in-map", json!({ "at": [-3, -3, 0] }));
    assert_eq!(inside["standing"], "blocked");
    // The button stops who walks into it, exactly as before.
    assert_eq!(walk(), usual);
    assert_eq!(usual[0]["position"][0], 1.093);
    // And back.
    game.done("change-things", steps(false));
    assert_eq!(game.text(), MAP);
    // A shape that holds light back can't be unseen.
    let (message, _) = game.refused(json!([
        { "names": ["hall"], "set": { "shadow": true, "unseen": true } },
    ]));
    assert!(message.contains("holds no light back"), "{message}");
}

#[test]
fn copies_get_free_names_and_later_steps_can_choose_them() {
    let game = Game::new("copies");
    let steps = json!([
        { "names": ["hall"], "copy": { "by": [0, 2, 0], "count": 2 } },
        { "new": 0, "set": { "speed": 9 } },
        { "lines": [9], "delete": true },
    ]);
    game.write(MAP);
    let read = game.done("read-map", json!({}));
    let mut input = json!({ "steps": steps, "only_try": true });
    let (code, error) = game.call("change-things", input.clone());
    assert_eq!(
        (code, &error["problems"][0]["field"]),
        (2, &json!("revision"))
    );
    input["revision"] = read["revision"].clone();
    let tried = game.done("change-things", input.clone());
    assert_eq!(
        (&tried["written"], game.text()),
        (&json!(false), MAP.into())
    );

    input["only_try"] = json!(false);
    let changed = game.done("change-things", input.clone());
    let new = "entity door  name hall-2  move \"0 0 2\"  speed 9  wait -1
box min 4 1.5 0  max 4.2 2.5 2  texture metal  entity hall-2
entity door  name hall-3  move \"0 0 2\"  speed 9  wait -1
box min 4 3.5 0  max 4.2 4.5 2  texture metal  entity hall-3
entity button";
    let expected = MAP.replace("entity button", new);
    let expected = expected.replace("light at 0 0 3  radius 8\n", "");
    assert_eq!(game.text(), expected);
    assert_eq!(changed["steps"], json!([[7, 8, 9, 10], [7, 8, 9, 10], []]));
    assert_eq!(changed["lines"][0]["line"], 7);
    assert_eq!(
        changed["gone"],
        json!([{ "line": 9, "text": "light at 0 0 3  radius 8" }])
    );
    assert_eq!(tried["lines"], changed["lines"]);

    // The numbers are from another version now.
    let (code, error) = game.call("change-things", input);
    assert_eq!(code, 1);
    assert!(error["message"].as_str().unwrap().contains("changed since"));
}

#[test]
fn shapes_become_an_entity_change_hands_and_go_back() {
    let game = Game::new("owners");
    let steps = json!([
        { "add": ["# new", { "kind": "box", "values": {
            "min": [6, 0, 0], "max": [7, 1, 2], "texture": "crate"
        } }] },
        { "new": 0, "parts": "shapes", "move": [0, 1, 0] },
    ]);
    // The comment has no place.
    assert!(game.refused(steps).0.contains("steps[1]"));

    let add = json!({ "add": [
        { "kind": "box", "values": { "min": [6, 0, 0], "max": [7, 1, 2], "texture": "crate" } },
        { "kind": "entity", "type": "relay", "values": { "name": "later", "target": "hall" } },
        { "kind": "ambient", "values": { "ambient": [9, 9, 9] } },
    ] });
    let made = game.after(json!([
        add,
        { "names": ["hall"], "add_to": "bell" },
        { "names": ["bell"], "release": true },
    ]));
    // Both entities are gone with their last shape.
    let bare = MAP.lines().filter(|line| !line.starts_with("entity"));
    let bare: Vec<_> = bare
        .map(|line| {
            line.replace("  entity hall", "")
                .replace("  entity bell", "")
        })
        .collect();
    let added = "box  min 6 0 0  max 7 1 2  texture crate\n\
        entity relay  name later  target hall\nambient 9 9 9\n";
    assert_eq!(made, bare.join("\n") + "\n" + added);

    let made = game.after(json!([
        { "add": ["box min 6 0 0  max 7 1 2  texture crate"] },
        { "new": 0, "make_entity": { "type": "door", "name": "side", "values": { "speed": 1 } } },
        { "new": 1, "set": { "wait": 5 } },
    ]));
    let added = "entity door  name side  move \"0 0 2\"  speed 1  wait 5\n\
        box min 6 0 0  max 7 1 2  texture crate  entity side\n";
    assert_eq!(made, MAP.to_owned() + added);
}

#[test]
fn shapes_with_their_own_wind_change_as_others_do() {
    let game = Game::new("wind");
    let wind = "force min 4 -3 0  max 5 3 2  push 9 0 0  entity hall  switch hall\n";
    let after = |step: Value| {
        game.write(&format!("{MAP}{wind}"));
        game.done("change-things", json!({ "steps": [step] }));
        game.text()
    };
    let cut = after(json!({ "names": ["hall"], "cut": { "axis": "z", "keep": "back" } }));
    assert!(
        cut.contains("max 4.2 0.5 1") && cut.ends_with(wind),
        "{cut}"
    );
    let hollow = after(json!({ "names": ["hall"], "hollow": 0.05 }));
    assert!(hollow.ends_with(wind), "{hollow}");
    // Released shapes leave their door, which still switches the wind.
    let released = after(json!({ "names": ["hall"], "release": true }));
    assert!(released.contains("entity door  name hall"), "{released}");
    assert!(released.contains("push 9 0 0  switch hall"), "{released}");
    let deleted = after(json!({ "names": ["hall"], "delete": true }));
    assert!(!deleted.contains("hall"), "{deleted}");
    game.write(&format!("{MAP}{}", wind.replace("  entity hall", "")));
    game.done(
        "change-things",
        json!({ "steps": [{ "names": ["hall"], "delete": true }] }),
    );
    assert!(game.text().ends_with("push 9 0 0\n"), "{}", game.text());
    let named = after(json!({ "names": ["hall"], "set": { "name": "big hall" } }));
    let both = "entity \"big hall\"  switch \"big hall\"";
    assert!(named.contains(both), "{named}");
}

#[test]
fn boxes_are_hollowed_and_cut() {
    let game = Game::new("hollow");
    let read = game.done("read-map", json!({}));
    let steps = json!([
        { "names": ["hall"], "cut": { "axis": "z", "keep": "back" } },
        { "lines": [10], "hollow": 0.5 },
        { "new": 1, "cut": { "axis": [0, 0, 1], "through": [0, 0, 3.5] } },
    ]);
    let input = |steps: &Value| json!({ "revision": read["revision"], "steps": steps });
    let (code, error) = game.call("change-things", input(&steps));
    assert_eq!((code, game.text()), (1, MAP.into()));
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("steps[2]"), "{message}");
    assert!(message.contains("doesn't go through"), "{message}");

    let steps = json!([steps[0], steps[1]]);
    let changed = game.done("change-things", input(&steps));
    let line = "box min -5 -5 0  max -1 -1 3  texture crate";
    let map = with(&[(
        6,
        "box min 4 -0.5 0  max 4.2 0.5 1  texture metal  entity hall  # panel",
    )]);
    let walls = shape_tools::alter::hollowed(line, 0.5).unwrap();
    assert_eq!(walls.len(), 6);
    assert_eq!(game.text(), map.replace(line, &walls.join("\n")));
    assert_eq!(changed["steps"][1], json!([10, 11, 12, 13, 14, 15]));
}

#[test]
fn nothing_is_written_if_a_later_step_fails_and_errors_say_what_is_possible() {
    let game = Game::new("refused-steps");
    let good = json!({ "names": ["hall"], "set": { "speed": 1 } });
    for (step, message, fix) in [
        (
            json!({ "names": ["hal"], "delete": true }),
            "\"hal\"",
            "bell, hall",
        ),
        (
            json!({ "names": ["hall"], "set": { "sped": 1 } }),
            "door \"hall\" on line 5: it has no value \"sped\"",
            "speed",
        ),
        (
            json!({ "names": ["hall"], "set": { "speed": "fast" } }),
            "speed",
            "",
        ),
        (
            json!({ "names": ["hall"], "side": "+q", "set": { "texture": "crate" } }),
            "box on line 6",
            "",
        ),
        (
            json!({ "names": ["hall"], "link": { "to": "bell" } }),
            "no links",
            "",
        ),
        (
            json!({ "names": ["bell"], "link": { "to": "x" } }),
            "\"x\"",
            "hall",
        ),
        (
            json!({ "names": ["hall"], "make_entity": { "type": "dor" } }),
            "\"dor\"",
            "door",
        ),
        (
            json!({ "names": ["hall"], "make_entity": { "type": "door", "name": "bell" } }),
            "already",
            "free one",
        ),
        (
            json!({ "names": ["hall"], "resize": [0, null, null] }),
            "above 0",
            "",
        ),
        (
            json!({ "names": ["hall"], "move": [5000, 0, 0] }),
            "line 6",
            "",
        ),
        (
            json!({ "names": ["hall"], "hollow": 0.5 }),
            "Make them thinner",
            "",
        ),
        (json!({ "names": ["hall"] }), "does 0", "make_entity"),
        (
            json!({ "names": ["hall"], "set": { "name": "a\u{7}b" } }),
            "control characters",
            "",
        ),
        (
            json!({ "names": ["hall"], "delete": true, "release": true }),
            "does 2",
            "",
        ),
        (
            json!({ "delete": true }),
            "in 0",
            "names, paths, lines or new",
        ),
        (json!({ "new": 5, "delete": true }), "from 0 to 0", ""),
        (
            json!({ "names": ["hall"], "move": [1, 0, 0], "keep": ["-x"] }),
            "keep works only with resize or grow",
            "",
        ),
        (json!({ "add": ["bax"] }), "in the line: bax", ""),
        (json!({ "add": [{ "kind": "lamp" }] }), "\"lamp\"", "light"),
        (
            json!({ "names": ["hall"], "parts": "entity", "delete": true }),
            "no entity has the name",
            "",
        ),
    ] {
        let error = game.refused(json!([good, step]));
        assert!(
            error.0.contains("nothing was changed: steps[1]: "),
            "{error:?}"
        );
        assert!(error.0.contains(message), "{step}: {error:?}");
        assert!(error.1.contains(fix), "{step}: {error:?}");
    }
}

#[test]
fn steps_that_change_nothing_leave_nothing_to_undo() {
    let game = Game::new("nothing");
    let steps = json!([{ "names": ["hall"], "set": { "speed": 4 } }]);
    let same = game.done("change-things", json!({ "steps": steps }));
    assert_eq!(
        (&same["written"], &same["can_undo"], game.text()),
        (&json!(false), &json!(0), MAP.into())
    );
}

#[test]
fn an_agent_places_turns_and_changes_models() {
    let game = Game::new("change-models");
    let models = game.agent.0.join("game/models");
    fs::create_dir_all(&models).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(models.join("drum.glb"), drum).unwrap();
    let after = |steps: Value| {
        let text = game.after(steps);
        let new = text.lines().filter(|line| !MAP.contains(line));
        new.map(String::from).collect::<Vec<_>>()
    };
    let add = json!({ "add": [
        { "kind": "model", "values": { "model": "drum", "at": [3, 3, 0], "solid": "box" } },
        "model drum at 3 5 0  # second",
    ] });
    let first = "model drum  at 3 3 0  solid box";
    let second = "model drum at 3 5 0  # second";
    assert_eq!(after(json!([add])), [first, second]);
    for (step, expected) in [
        (
            json!({ "rotate": { "axis": "z", "degrees": 30 } }),
            "model drum  at 3 3 0  solid box  turn 30",
        ),
        (
            json!({ "rotate": { "axis": "x", "degrees": 90 }, "around": [0, 0, 0] }),
            "model drum  at 3 0 3  solid box  roll 90",
        ),
        (
            json!({ "scale": 1.5 }),
            "model drum  at 3 3 0  solid box  scale 1.5",
        ),
        (
            json!({ "set": { "model": "yard/box", "solid": "none", "scale": 2 } }),
            "model yard/box  at 3 3 0  solid none  scale 2",
        ),
        (
            json!({ "move": [0, 0, 1] }),
            "model drum  at 3 3 1  solid box",
        ),
    ] {
        let mut step = step;
        step["new"] = json!(0);
        let one = json!({ "add": [{ "kind": "model", "values": {
            "model": "drum", "at": [3, 3, 0], "solid": "box" } }] });
        assert_eq!(after(json!([one, step])), [expected]);
    }
    // Both turn around the middle of both.
    let turned = after(json!([add, { "new": 0, "rotate": { "axis": "z", "degrees": 180 } }]));
    assert_eq!(turned.len(), 2);
    assert!(turned[0].starts_with("model drum  at 3 5"), "{turned:?}");

    // They can belong to an entity, and follow its name.
    let owned = after(json!([
        add,
        { "new": 0, "make_entity": { "type": "door", "name": "lid" } },
        { "names": ["lid"], "set": { "name": "big lid" } },
        { "names": ["big lid"], "move": [1, 0, 0] },
    ]));
    assert_eq!(owned.len(), 3, "{owned:?}");
    assert!(owned[0].starts_with("entity door  name \"big lid\""));
    assert_eq!(
        owned[1],
        "model drum  at 4 3 0  solid box  entity \"big lid\""
    );
    assert_eq!(
        owned[2],
        "model drum at 4 5 0  entity \"big lid\"  # second"
    );
    let released = after(json!([
        add,
        { "new": 0, "make_entity": { "type": "door", "name": "lid" } },
        { "names": ["lid"], "release": true },
    ]));
    assert_eq!(released, [first, second]);

    for (step, why) in [
        (json!({ "scale": [2, 1, 1] }), "all three axes alike"),
        (json!({ "set": { "solid": "yes" } }), "hull, box or none"),
        (json!({ "set": { "texture": "crate" } }), "it has no value"),
        (json!({ "hollow": 0.1 }), ""),
    ] {
        let mut step = step;
        step["new"] = json!(0);
        let (message, fix) = game.refused(json!([add, step]));
        assert!((message + &fix).contains(why), "{step}");
    }
    let nameless = json!([{ "add": [{ "kind": "model", "values": { "at": [0, 0, 0] } }] }]);
    let (message, _) = game.refused(nameless);
    assert!(message.contains("model is missing"), "{message}");

    // Only a missing file is a problem, until it is gone.
    game.write(MAP);
    let lost = json!({ "steps": [add, { "new": 0, "set": { "model": "lost" } }] });
    let made = game.done("change-things", lost);
    let warnings = made["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{made}");
    assert!(warnings[0].to_string().contains("models/lost.glb"));
    let lines = json!([warnings[0]["line"]]);
    let gone =
        json!({ "revision": made["revision"], "steps": [{ "lines": lines, "delete": true }] });
    let gone = game.done("change-things", gone);
    // The other one still has it.
    assert_eq!(
        (gone["warnings"].as_array(), gone["solved"].as_array()),
        (Some(&vec![]), Some(&vec![]))
    );
}

#[test]
fn one_change_can_reach_more_places_than_edit_map_takes_edits() {
    let game = Game::new("many-places");
    let lines = "box min 1 1 0  max 2 2 1  texture crate\n# another\n".repeat(1100);
    game.write(&(MAP.to_owned() + &lines));
    let read = game.done("read-map", json!({ "to": 1 }));
    let crates: Vec<usize> = (0..1100).map(|i| 11 + 2 * i).collect();
    let input = json!({
        "revision": read["revision"],
        "steps": [{ "lines": crates, "set": { "texture": "metal" } }],
        "only_try": true,
    });
    let tried = game.done("change-things", input);
    assert_eq!(tried["steps"][0].as_array().unwrap().len(), 1100);
    // The answer stays short, whatever changes.
    assert_eq!(tried["lines"].as_array().unwrap().len(), 100);
    assert!(tried.to_string().len() < 20_000);
}

#[test]
fn errors_keep_the_numbers_in_the_name_of_an_entity() {
    let game = Game::new("name-with-line");
    game.write(&format!("{MAP}entity relay  name \"mine 5 gate\"\n"));
    let read = game.done("read-map", json!({ "to": 1 }));
    let input = json!({
        "revision": read["revision"],
        "steps": [{ "lines": [4], "delete": true }, { "lines": [11], "set": { "sped": 1 } }],
    });
    let (_, error) = game.call("change-things", input);
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("relay \"mine 5 gate\" on line 11: "),
        "{message}"
    );
}

#[test]
fn a_map_that_is_missing_says_how_to_find_the_right_one() {
    let game = Game::new("missing-map");
    for command in ["read-map", "list-things", "undo-map"] {
        let input = json!({ "folder": "game", "map": "maps/none.map" });
        let (code, error) = game.agent.json(&[command, "--input", &input.to_string()]);
        assert_eq!((code, &error["message"]), (1, &json!("does not exist")));
        let fix = error["fix"].as_str().unwrap();
        assert!(fix.contains("list-maps"), "{command}: {error}");
    }
}

const PATH: &str = "path rails  at 0 0 5  at 20 0 5 radius 5  at 20 20 5  # the line\n";

/// What follows the map at the top after these steps, if a path was there.
fn path_after(game: &Game, steps: Value) -> String {
    game.write(&format!(
        "{MAP}{PATH}sweep rails  min -1 0  max 1 1  texture crate\n"
    ));
    game.done("change-things", json!({ "steps": steps }));
    game.text().strip_prefix(MAP).unwrap().to_owned()
}

#[test]
fn an_agent_bends_renames_and_deletes_a_path_by_name() {
    let game = Game::new("paths");
    let bend = |points: Value| {
        let text = path_after(&game, json!([{ "paths": ["rails"], "points": points }]));
        text.lines().next().unwrap().to_owned()
    };
    let cases = [
        (
            json!([{ "move": { "point": 1, "to": [0, 5, 6] } }]),
            "at 0 5 6  at 20 0 5 radius 5  at 20 20 5",
        ),
        (
            json!([{ "radius": { "point": 2, "radius": 8 } }]),
            "at 0 0 5  at 20 0 5 radius 8  at 20 20 5",
        ),
        (
            json!([{ "add": { "at": [9, 20, 5] } }]),
            "at 0 0 5  at 20 0 5 radius 5  at 20 20 5  at 9 20 5",
        ),
        (
            json!([{ "add": { "at": [10, 0, 5], "after": 1 } }, { "remove": { "point": 1 } }]),
            "at 10 0 5  at 20 0 5 radius 5  at 20 20 5",
        ),
    ];
    for (points, expected) in cases {
        assert_eq!(bend(points), format!("path rails  {expected}  # the line"));
    }

    let steps = json!([{ "paths": ["rails"], "set": { "path": "metro", "closed": true } }]);
    let text = path_after(&game, steps);
    let mut lines = text.lines();
    let path = lines.next().unwrap();
    assert!(
        path.starts_with("path metro  ") && path.contains("closed"),
        "{path}"
    );
    assert!(lines.next().unwrap().starts_with("sweep metro "), "{text}");
    let steps = json!([{ "paths": ["rails"], "delete": true }]);
    assert_eq!(path_after(&game, steps), "");
}

#[test]
fn a_path_that_does_not_work_is_refused_with_what_to_do() {
    let game = Game::new("bad-paths");
    let add = json!({ "add": [PATH.trim()] });
    for (change, expected) in [
        (
            json!({ "points": [{ "radius": { "point": 2, "radius": 50 } }] }),
            "radius",
        ),
        (
            json!({ "points": [{ "move": { "point": 9, "to": [0, 0, 0] } }] }),
            "9",
        ),
        (
            json!({ "points": [{ "remove": { "point": 0 } }] }),
            "count from 1",
        ),
        (json!({ "lay": { "set": "canal" } }), "canal"),
        (json!({ "lay": { "set": "groups/../../x.group" } }), ".."),
    ] {
        let mut step = change;
        step["paths"] = json!(["rails"]);
        let (message, fix) = game.refused(json!([add, step]));
        assert!(
            format!("{message} {fix}").contains(expected),
            "{message} {fix}"
        );
    }
    let (message, fix) = game.refused(json!([{ "paths": ["rails"], "delete": true }]));
    assert!(message.contains("rails"), "{message} {fix}");
}

#[test]
fn an_agent_lays_rails_or_a_group_of_the_project_along_a_path() {
    let game = Game::new("lay");
    let lay = |lay: Value| {
        let text = game.after(json!([
            { "add": [PATH.trim()] },
            { "paths": ["rails"], "lay": lay },
        ]));
        text.strip_prefix(&format!("{MAP}{PATH}"))
            .unwrap()
            .to_owned()
    };
    let rails = lay(json!({ "set": "rails" }));
    assert_eq!(rails.matches("sweep rails ").count(), 2, "{rails}");
    assert_eq!(rails.matches("repeat rails ").count(), 1, "{rails}");
    let road = lay(json!({ "set": "road", "width": 8, "materials": { "concrete": "metal" } }));
    assert!(
        road.contains("min -3.75 ") && road.contains("texture metal"),
        "{road}"
    );

    let groups = game.agent.0.join("game/groups");
    fs::create_dir_all(&groups).unwrap();
    let pipe =
        "isotope-group 1\npath a at 0 0 0 at 5 0 0\nsweep a min -1 2 max 1 4 texture metal\n";
    fs::write(groups.join("pipe.group"), pipe).unwrap();
    let pipe = lay(json!({ "set": "groups/pipe.group" }));
    assert!(pipe.trim().starts_with("sweep rails "), "{pipe}");
    assert_eq!(pipe.trim().lines().count(), 1, "{pipe}");
}

#[test]
fn rails_lie_as_far_above_their_path_as_an_agent_says() {
    let game = Game::new("lay-height");
    let text = game.after(json!([
        { "add": ["path tops  at 0 30 0.2  at 20 30 0.2"] },
        { "paths": ["tops"], "lay": { "set": "rails", "height": -0.2 } },
    ]));
    let new = text.strip_prefix(MAP).unwrap();
    assert_eq!(
        new,
        "path tops  at 0 30 0.2  at 20 30 0.2\n\
         sweep tops  min -0.8 -0.1  max -0.7 0  texture metal\n\
         sweep tops  min 0.7 -0.1  max 0.8 0  texture metal\n\
         repeat tops  every 0.6  min -0.1 -1.1 -0.2  max 0.1 1.1 -0.1  texture planks\n"
    );
    let lay = json!({ "set": "rails", "height": 1000 });
    let (message, _) = game.refused(json!([
        { "add": ["path tops  at 0 30 0.2  at 20 30 0.2"] },
        { "paths": ["tops"], "lay": lay },
    ]));
    assert!(message.contains("height"), "{message}");
}

#[test]
fn two_paths_that_share_a_track_get_its_rails_once() {
    let game = Game::new("lay-shared");
    // They are the same from 9 to 14 m, where the side one begins to bend.
    let paths = json!({ "add": [
        "path main  at 0 30 0  at 40 30 0",
        "path side  at 9 30 0  at 25 30 0 radius 11  at 25 10 0",
    ] });
    // How far along the x axis the shapes of each pair flicker.
    let flickers = || {
        let compiled = game.done("compile-map", json!({ "quality": "preview" }));
        let warnings = compiled["warnings"].as_array().unwrap().iter();
        let messages = warnings.filter_map(|w| w["message"].as_str());
        let places = messages.filter_map(|message| message.split_once(" flicker at "));
        places
            .map(|(_, place)| place.split(' ').next().unwrap().parse().unwrap())
            .collect::<Vec<f64>>()
    };
    // Written by hand, both have their rails where they are the same.
    let rails = |path: &str| {
        json!([
            format!("sweep {path}  min -0.8 0.1  max -0.7 0.2  texture metal"),
            format!("sweep {path}  min 0.7 0.1  max 0.8 0.2  texture metal"),
        ])
    };
    game.after(json!([paths, { "add": rails("main") }, { "add": rails("side") }]));
    let twice = flickers();
    assert!(twice.iter().any(|x| *x < 14.0), "{twice:?}");

    let text = game.after(json!([
        paths,
        { "paths": ["main", "side"], "lay": { "set": "rails" } },
    ]));
    let new: Vec<&str> = text.strip_prefix(MAP).unwrap().lines().skip(2).collect();
    assert_eq!(new.len(), 6, "{text}");
    for line in &new[..3] {
        assert!(line.contains(" main ") && !line.contains("from"), "{line}");
    }
    for line in &new[3..] {
        let (_, from) = line
            .split_once(" side ")
            .unwrap()
            .1
            .split_once("  from ")
            .unwrap();
        // 1 cm beside the other path, a little into the bend.
        let from: f64 = from.parse().unwrap();
        assert!((5.0..5.6).contains(&from), "{line}");
    }
    // What is left is where the tracks part: there the rails and sleepers cross each other.
    let once = flickers();
    assert!(once.iter().all(|x| *x > 14.0), "{once:?}");

    // The other order gives the first part to the side path, and the same map to see.
    let text = game.after(json!([
        paths,
        { "paths": ["side"], "lay": { "set": "rails" } },
        { "paths": ["main"], "lay": { "set": "rails" } },
    ]));
    let rails = text.lines().filter(|line| line.starts_with("sweep main "));
    let parts: Vec<&str> = rails
        .filter_map(|line| line.split_once("  texture metal"))
        .map(|(_, part)| part)
        .collect();
    assert_eq!(parts.len(), 4, "{text}");
    assert!(
        parts[0] == "  to 9" && parts[1].starts_with("  from 14."),
        "{text}"
    );
    assert!(flickers().iter().all(|x| *x > 14.0));
}

#[test]
fn an_agent_puts_a_train_and_its_stops_on_a_path() {
    let game = Game::new("put-on");
    let text = game.after(json!([
        { "add": [PATH.trim()] },
        { "add": ["box min -2 3 7  max 2 5 8  texture metal", "entity stop  name end"] },
        { "new": 1, "parts": "shapes", "make_entity": { "type": "train", "name": "tram" } },
        { "names": ["tram"], "put_on": { "path": "rails", "height": 0.5 } },
        { "names": ["end"], "set": { "at": [30, 9, 0] } },
        { "names": ["end"], "put_on": { "path": "rails" } },
    ]));
    let new = text.strip_prefix(&format!("{MAP}{PATH}")).unwrap();
    assert_eq!(
        new,
        "entity train  name tram  path rails\n\
         box min -2 -1 5.5  max 2 1 6.5  texture metal  entity tram\n\
         entity stop  name end  at \"20 9 5\"  path rails\n"
    );

    for (step, expected) in [
        (
            json!({ "names": ["hall"], "put_on": { "path": "rails" } }),
            "the door on line 5 can't follow a path",
        ),
        (
            json!({ "names": ["bell"], "put_on": { "path": "metro" } }),
            "the map has rails",
        ),
        (
            json!({ "paths": ["rails"], "put_on": { "path": "rails" } }),
            "only entities can",
        ),
    ] {
        let (message, _) = game.refused(json!([{ "add": [PATH.trim()] }, step]));
        assert!(message.to_lowercase().contains(expected), "{message}");
    }
}

#[test]
fn a_closed_path_gets_rails_and_a_train_and_compile_map_says_what_is_in_its_way() {
    let game = Game::new("ride");
    let text = game.after(json!([
        { "add": ["path loop  at 0 30 0 radius 6  at 20 30 0 radius 6  at 20 50 0 radius 6  at 0 50 0 radius 6  closed"] },
        { "paths": ["loop"], "lay": { "set": "rails" } },
        { "add": ["box min 8 24 0  max 12 26 0.3  texture metal"] },
        { "new": 2, "make_entity": { "type": "train", "name": "tram",
            "values": { "axles": 2.5, "speed": 6, "runs": true } } },
        { "names": ["tram"], "put_on": { "path": "loop" } },
        { "add": ["entity stop  name market  path loop  at \"20 40 0\"  wait 5"] }
    ]));
    let hits = || {
        let compiled = game.done("compile-map", json!({ "quality": "preview" }));
        let warnings = compiled["warnings"].as_array().unwrap().iter();
        let messages = warnings.map(|w| w["message"].as_str().unwrap().to_owned());
        messages
            .filter(|message| message.contains("path"))
            .collect::<Vec<_>>()
    };
    assert_eq!(hits(), [""; 0]);
    game.write(&(text.clone() + "box min 10 49 0  max 10.5 51 3  texture tiles\n"));
    let wall = text.lines().count() + 1;
    let [hit] = &hits()[..] else {
        panic!("{:?}", hits());
    };
    let expected = format!("the train goes through the shape on line {wall} from ");
    assert!(hit.starts_with(&expected), "{hit}");
}

#[test]
fn the_number_for_saves_is_set_and_stays() {
    let game = Game::new("saves");
    let made = game.after(json!([
        { "add": [{ "kind": "saves", "values": { "saves": 3 } }] },
        { "new": 0, "set": { "saves": 4294967295u32 } },
        { "names": ["hall"], "move": [1, 0, 0] },
    ]));
    assert!(made.ends_with("crate\nsaves 4294967295\n"), "{made}");

    game.write(&format!("{MAP}saves 2  # new way out\n"));
    game.done(
        "change-things",
        json!({ "steps": [{ "names": ["bell"], "delete": true }] }),
    );
    assert!(game.text().ends_with("saves 2  # new way out\n"));

    let (message, _) = game.refused(json!([{ "add": ["saves 1", "saves 2"] }]));
    assert!(message.contains("already has saves"), "{message}");
    let zero = json!([{ "add": [{ "kind": "saves", "values": { "saves": 0 } }] }]);
    let (message, _) = game.refused(zero);
    assert!(message.contains("must be from 1"), "{message}");
}

#[test]
fn entities_that_saves_do_not_recognize_are_reported() {
    let game = Game::new("nameless");
    let about_names = |answer: &Value, list: &str| -> Vec<(Option<u64>, String)> {
        let warnings = answer[list].as_array().unwrap().iter();
        let warnings = warnings.map(|w| (w["line"].as_u64(), w["message"].as_str().unwrap()));
        let found = warnings.filter(|(_, message)| message.contains("no name"));
        found.map(|(line, text)| (line, text.to_owned())).collect()
    };
    let compiled = |text: &str| {
        game.write(text);
        let compiled = game.done("compile-map", json!({ "quality": "preview" }));
        about_names(&compiled, "warnings")
    };
    // What has a name is fine, and a teleporter remembers nothing.
    let more = "entity music\nentity music name \"\"\nentity music name song\nentity teleporter\n";
    let text = format!("{MAP}{more}");
    assert_eq!(compiled(&text), []);
    let message = "this music has no name, so saved games don't recognize it after a change of it";
    let expected = [11, 12].map(|line| (Some(line), message.to_owned()));
    assert_eq!(compiled(&format!("{text}saves 1\n")), expected);

    // So does the command that made one.
    let steps = json!({ "steps": [{ "add": ["entity music"] }] });
    let made = game.done("change-things", steps);
    assert_eq!(
        about_names(&made, "warnings"),
        [(Some(16), message.to_owned())]
    );
    let named = json!({ "revision": made["revision"], "steps": [{ "lines": [11], "set": { "name": "other" } }] });
    let named = game.done("change-things", named);
    assert_eq!(about_names(&named, "warnings"), []);
    assert_eq!(about_names(&named, "solved").len(), 1);

    let many = compiled(&format!("{MAP}saves 1\n{}", "entity music\n".repeat(23)));
    assert_eq!(many.len(), 21);
    let last = "3 more entities that remember something have no name";
    assert_eq!(many[20], (None, last.to_owned()));
}
