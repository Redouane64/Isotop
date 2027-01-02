// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What agents can ask about a map without reading its lines.

mod editor;

use commands::{Call, Error};
use editor::Project;
use serde_json::{Value, json};
use std::fs;

const MAP: &str = "isotope-map 1
# A comment
spawn at 2 2 0  facing 90
box min 0 0 -0.2  max 8 8 0  texture ground
box min 0 8 0  max 8 8.2 3  texture wall  on +x metal  tile 2
light at 4 4 3  radius 12
entity door  name \"hall door\"  move \"0 0 2\"
entity door  name hall  move \"0 0 2\"
box min 1 6 0  max 2 6.2 2  texture metal  entity hall
box min 5 5 0  max 7 7 1  turn 45  texture crate
water min 0 0 0  max 1 1 1  texture water
entity trigger  target \"hall nobody\"  min \"3 0 0\"  max \"4 1 2\"
ladder min 0 4 0  max 0.5 5 3  facing 180
";

fn project(test: &str, map: &str) -> Project {
    let project = Project::new(test);
    project.write_map(map);
    project
}

/// Adds the map to the input.
fn input(mut input: Value) -> Value {
    input["folder"] = "game".into();
    input["map"] = "maps/test.map".into();
    input
}

fn lines(list: &Value) -> Vec<u64> {
    let things = list["things"].as_array().unwrap().iter();
    things
        .map(|thing| thing["line"].as_u64().unwrap())
        .collect()
}

fn refused(project: &mut Project, command: &str, wanted: Value) -> String {
    let call = Call {
        command,
        input: input(wanted),
        confirmed: false,
    };
    let error = project.commands.run(&mut project.context, call);
    let error = error.expect_err("this must be refused");
    assert!(matches!(error, Error::InvalidInput { .. }), "{error}");
    error.to_string()
}

#[test]
fn things_say_what_their_lines_mean() {
    let mut project = project("list", MAP);
    let list = project.run("list-things", input(json!({})));
    let read = project.run("read-map", input(json!({})));
    assert_eq!(list["revision"], read["revision"]);
    assert_eq!(list["count"], 11);
    assert_eq!(lines(&list), Vec::from_iter(3..14));
    assert!(list.get("next").is_none());
    assert_eq!(
        list["things"][0],
        json!({
            "line": 3, "kind": "spawn", "values": { "at": "2 2 0", "facing": "90" },
            "middle": [2.0, 2.0, 0.0],
        })
    );
    assert_eq!(
        list["things"][2],
        json!({
            "line": 5, "kind": "box",
            "values": { "min": "0 8 0", "max": "8 8.2 3", "texture": "wall", "tile": "2" },
            "sides": [{ "side": "+x", "texture": "metal" }],
            "bounds": [[0.0, 8.0, 0.0], [8.0, 8.2, 3.0]],
            "middle": [4.0, 8.1, 1.5], "size": [8.0, 0.2, 3.0],
        })
    );
    // The door has the place of its shape, and the one without a shape has none.
    assert_eq!(
        list["things"][5],
        json!({
            "line": 8, "kind": "entity", "type": "door", "name": "hall",
            "values": { "move": "0 0 2" },
            "bounds": [[1.0, 6.0, 0.0], [2.0, 6.2, 2.0]],
            "middle": [1.5, 6.1, 1.0], "size": [1.0, 0.2, 2.0],
            "shapes": [9],
            "linked_from": [{ "property": "target", "line": 12 }],
        })
    );
    let other = &list["things"][4];
    assert!(other.get("middle").is_none());
    assert_eq!(other["problems"].as_array().unwrap().len(), 1, "{other}");
    assert_eq!(
        list["things"][6]["entity"],
        json!({ "type": "door", "name": "hall", "line": 8 })
    );
    // 2 m by 2 m, turned by 45 degrees.
    let crate_ = &list["things"][7];
    assert_eq!(
        crate_["bounds"],
        json!([[4.586, 4.586, 0.0], [7.414, 7.414, 1.0]])
    );
    assert_eq!(crate_["size"], json!([2.828, 2.828, 1.0]));
    let trigger = &list["things"][9];
    let link = json!([{ "property": "target", "name": "hall", "line": 8 }]);
    assert_eq!(trigger["links_to"], link);
    let problem = trigger["problems"][0].as_str().unwrap();
    assert!(problem.contains("nobody"), "{problem}");
}

#[test]
fn a_light_says_what_switches_it() {
    let text = "isotope-map 1\nspawn at 0 0 0\nentity lamp name hall\nlight at 1 2 3 radius 4 entity hall\n";
    let mut project = project("lamps", text);
    let list = project.run("list-things", input(json!({})));
    let (lamp, light) = (&list["things"][1], &list["things"][2]);
    assert_eq!(
        (&lamp["shapes"], &lamp["middle"]),
        (&json!([4]), &json!([1.0, 2.0, 3.0]))
    );
    assert_eq!(
        light["entity"],
        json!({ "type": "lamp", "name": "hall", "line": 3 })
    );
    let list = project.run("list-things", input(json!({ "belongs_to": "hall" })));
    assert_eq!(lines(&list), [4]);
}

#[test]
fn sprites_and_marks_have_a_place_a_size_and_values() {
    let text = "isotope-map 1\nspawn at 0 0 0\nentity door name hall\n\
        box min 0 0 0 max 2 1 2 texture wall entity hall\n\
        mark arrow at 1 0 1 facing 0 -1 0 size 0.5 entity hall\n\
        sprite glow at 5 5 2 size 1 height 2 blend add\n";
    let mut project = project("pictures", text);
    let mut list = |filter| project.run("list-things", input(filter));
    let door = list(json!({ "name": "hall" }));
    assert_eq!(door["things"][0]["shapes"], json!([4, 5]));
    assert_eq!(
        list(json!({ "kind": "mark" }))["things"],
        json!([{
            "line": 5, "kind": "mark",
            "entity": { "type": "door", "name": "hall", "line": 3 },
            "values": { "mark": "arrow", "at": "1 0 1", "facing": "0 -1 0", "size": "0.5" },
            "bounds": [[0.75, 0.0, 0.75], [1.25, 0.0, 1.25]],
            "middle": [1.0, 0.0, 1.0], "size": [0.5, 0.0, 0.5],
        }])
    );
    assert_eq!(
        list(json!({ "kind": "sprite" }))["things"],
        json!([{
            "line": 6, "kind": "sprite",
            "values": {
                "sprite": "glow", "at": "5 5 2", "size": "1", "height": "2", "blend": "add",
            },
            "bounds": [[4.5, 4.5, 1.0], [5.5, 5.5, 3.0]],
            "middle": [5.0, 5.0, 2.0], "size": [1.0, 1.0, 2.0],
        }])
    );
    assert_eq!(lines(&list(json!({ "belongs_to": "hall" }))), [4, 5]);
    assert_eq!(lines(&list(json!({ "material": "glow" }))), [6]);
}

#[test]
fn filters_combine_and_long_lists_go_on() {
    let mut project = project("filters", MAP);
    for (filter, expected) in [
        (json!({ "kind": "shape" }), vec![4, 5, 9, 10]),
        (json!({ "kind": "water" }), vec![11]),
        (json!({ "type": "door" }), vec![7, 8]),
        (json!({ "name": "HALL" }), vec![7, 8]),
        (json!({ "name": "hall d" }), vec![7]),
        (json!({ "material": "metal" }), vec![5, 9]),
        (json!({ "material": "met" }), vec![]),
        (
            json!({ "material": "metal", "belongs_to": "hall" }),
            vec![9],
        ),
        (json!({ "lines": [12, 3, 2, 99] }), vec![3, 12]),
        (
            json!({ "inside": [[2, 6.2, 2], [1.5, 6.1, 1]] }),
            vec![8, 9],
        ),
        // A corner of the turned crate would be there without the turn.
        (json!({ "inside": [[5, 5, 0], [5.2, 5.2, 1]] }), vec![]),
        // All inside of the crate.
        (
            json!({ "inside": [[5.9, 5.9, 0.4], [6.1, 6.1, 0.6]] }),
            vec![10],
        ),
        // It only touches the floor. A player start has no size.
        (json!({ "inside": [[1.5, 1.5, 0], [2, 2, 1]] }), vec![3]),
    ] {
        let list = project.run("list-things", input(filter.clone()));
        assert_eq!(lines(&list), expected, "{filter}");
        assert_eq!(list["count"], expected.len(), "{filter}");
    }
    let some = json!({ "kind": "shape", "skip": 1, "limit": 2 });
    let some = project.run("list-things", input(some));
    assert_eq!((lines(&some), &some["next"]), (vec![5, 9], &json!(3)));
    let rest = json!({ "kind": "shape", "skip": 3, "limit": 2 });
    let rest = project.run("list-things", input(rest));
    assert_eq!(lines(&rest), [10]);
    assert!(rest.get("next").is_none());
    let far = json!({ "skip": usize::MAX });
    assert_eq!(lines(&project.run("list-things", input(far))), [0; 0]);

    let kind = refused(&mut project, "list-things", json!({ "kind": "lamp" }));
    assert!(kind.contains("light"), "{kind}");
    let far = json!({ "inside": [[0, 0, 0], [1, 1, 1e300]] });
    refused(&mut project, "list-things", far);
}

#[test]
fn details_say_what_counts_without_being_written() {
    let mut project = project("details", MAP);
    let wanted = json!({ "lines": [6, 9, 12], "details": true });
    let list = project.run("list-things", input(wanted));
    let [light, shape, trigger] = [0, 1, 2].map(|i| &list["things"][i]);
    assert_eq!(light["defaults"]["color"], "255 255 255");
    assert!(light["defaults"].get("radius").is_none());
    assert!(light["automatic"]["toward"].is_string());
    assert_eq!(shape["defaults"]["turn"], "0");
    assert!(shape["automatic"].get("entity").is_none());
    assert!(trigger["defaults"].get("min").is_none());
    assert!(!trigger["defaults"].as_object().unwrap().is_empty());
}

#[test]
fn a_shape_from_points_says_its_corners() {
    let map = format!("{MAP}hull at 0 0 5  at 1 0 5  at 0 1 5  at 0 0 6  texture rock\n");
    let mut project = project("corners", &map);
    let list = project.run("list-things", input(json!({ "kind": "hull" })));
    let corners = list["things"][0]["corners"].as_array().unwrap();
    assert_eq!(corners.len(), 4);
    assert!(corners.contains(&json!([0.0, 1.0, 5.0])));
}

#[test]
fn a_point_says_what_is_around_it() {
    let mut project = project("point", MAP);
    let mut at =
        |x: f64, y: f64, z: f64| project.run("find-in-map", input(json!({ "at": [x, y, z] })));
    // On the floor, 1 m in front of the door.
    let found = at(1.5, 5.0, 0.0);
    assert_eq!(found["contains"], json!([]));
    assert_eq!(found["below"]["line"], 4);
    assert_eq!(found["below"]["distance"], 0.0);
    assert_eq!(found["below"]["until"], 0.2);
    assert_eq!(found["below"]["side"], "+z");
    assert_eq!(found["below"]["material"], "ground");
    assert!(found.get("above").is_none());
    // The west corner of the turned crate is at 4.586 6, and its side goes away from there
    // by 45 degrees.
    assert_eq!(
        found["room"],
        json!({ "+x": 4.086, "-x": null, "+y": 1.0, "-y": null, "+z": null, "-z": 0.0 })
    );
    assert_eq!(found["standing"], "fits");
    let nearest = found["nearest"].as_array().unwrap();
    let nearest: Vec<_> = nearest
        .iter()
        .map(|n| (&n["line"], &n["distance"]))
        .collect();
    assert_eq!(nearest[0], (&json!(4), &json!(0.0)));
    // The ladder and the door are both 1 m away.
    assert_eq!(nearest[1], (&json!(9), &json!(1.0)));
    assert_eq!(nearest[2], (&json!(13), &json!(1.0)));
    assert_eq!(nearest[3], (&json!(5), &json!(3.0)));
    assert_eq!(nearest[4], (&json!(3), &json!(3.041)));
    let shape = &found["nearest"][1];
    assert_eq!(shape["entity"]["name"], "hall");

    // 1 m from the turned face of the crate, not from the box around it.
    let shift = 1.0 / 2f64.sqrt();
    let found = at(6.0 - 2.0 * shift, 6.0 - 2.0 * shift, 0.5);
    let near = found["nearest"].as_array().unwrap();
    let near = near.iter().find(|n| n["line"] == 10).unwrap();
    assert_eq!(near["distance"], 1.0);

    // In water, which does not stop anyone.
    let found = at(0.5, 0.5, 0.5);
    assert_eq!(found["contains"][0]["kind"], "water");
    assert_eq!(found["room"]["-z"], 0.5);
    assert_eq!(found["room"]["+z"], Value::Null);
    // In an area, with the feet on its edge.
    assert_eq!(at(3.5, 0.5, 0.0)["contains"][0]["type"], "trigger");

    let found = at(6.0, 6.0, 0.5);
    assert_eq!(found["contains"][0]["line"], 10);
    assert!(found.get("room").is_none() && found.get("below").is_none());
    assert_eq!(found["standing"], "blocked");
    // There is room for the point, but not for the shoulders.
    assert_eq!(at(1.5, 5.7, 0.0)["standing"], "blocked");
    assert_eq!(at(20.0, 20.0, 0.0)["standing"], "no-floor");
}

#[test]
fn a_line_says_what_it_meets_in_order() {
    let mut project = project("line", MAP);
    let mut hits = |wanted: Value| {
        let mut found = project.run("find-in-map", input(wanted));
        assert!(found.get("contains").is_none());
        found["hits"].take()
    };
    let along = hits(json!({ "from": [-1, 6.1, 0.5], "direction": [9, 0, 0] }));
    let along: Vec<_> = along.as_array().unwrap().iter().collect();
    assert_eq!(along.len(), 2);
    assert_eq!(
        *along[0],
        json!({
            "line": 9, "kind": "box", "entity": { "type": "door", "name": "hall", "line": 8 },
            "point": [1.0, 6.1, 0.5], "distance": 2.0, "until": 3.0,
            "side": "-x", "material": "metal", "is_solid": true,
        })
    );
    assert_eq!(along[1]["line"], 10);
    // The west corner of the crate is at y 6, and its edge there goes at 45 degrees.
    assert_eq!(along[1]["point"], json!([4.686, 6.1, 0.5]));

    // Down through water, and then the floor.
    let down = hits(json!({ "from": [0.5, 0.5, 3], "toward": [0.5, 0.5, -1] }));
    assert_eq!(down[0]["kind"], "water");
    assert_eq!(down[0]["material"], "water");
    assert_eq!(down[0]["is_solid"], false);
    assert_eq!(
        (&down[1]["line"], &down[1]["distance"]),
        (&json!(4), &json!(3.0))
    );
    // It ends before the floor.
    let short = hits(json!({ "from": [0.5, 0.5, 3], "toward": [0.5, 0.5, 0.5] }));
    assert_eq!(short.as_array().unwrap().len(), 1);
    let ladder = hits(json!({ "from": [0.25, 4.5, 4], "direction": [0, 0, -1] }));
    assert_eq!(ladder[0]["kind"], "ladder");
    assert!(ladder[0].get("material").is_none());
}

#[test]
fn the_parts_of_one_shape_are_one_thing() {
    let ring = "arch min 0 0 10  max 4 1 14  along y  from 0  to 360  thickness 0.5  texture wall";
    let ball = "sphere min 10 0 11  max 12 2 13  texture wall";
    let mut project = project("parts", &format!("{MAP}{ring}\n{ball}\n"));
    let through = json!({ "from": [-1, 0.5, 12], "direction": [1, 0, 0] });
    let through = project.run("find-in-map", input(through));
    let found = through["hits"].as_array().unwrap().iter();
    let found: Vec<_> = found.map(|hit| (&hit["line"], &hit["distance"])).collect();
    assert_eq!(
        found[..2],
        [(&json!(14), &json!(1.0)), (&json!(14), &json!(4.5))]
    );
    assert_eq!(found.len(), 3);
    assert_eq!(found[2].0, 15);
    // Its middle is where many parts meet.
    let middle = project.run("find-in-map", input(json!({ "at": [11, 1, 12] })));
    assert_eq!(middle["contains"][0]["line"], 15);
    let hole = project.run("find-in-map", input(json!({ "at": [2, 0.5, 12] })));
    assert_eq!(hole["contains"], json!([]));
}

#[test]
fn a_box_says_what_is_in_it() {
    let mut project = project("box", MAP);
    let wanted = json!({ "box": [[0, 0, 0], [3.5, 7, 1]] });
    let found = project.run("find-in-map", input(wanted));
    // Not the floor, which it only touches, and the door only once.
    assert_eq!(lines(&found), [3, 9, 11, 12, 13]);
    assert!(found.get("left_out").is_none());
}

#[test]
fn models_have_a_size_and_can_be_hit() {
    const MODELS: &str = "isotope-map 1
spawn at 0 -5 0
box min -9 -9 -1  max 9 9 0  texture ground
model drum at 3 0 0  scale 2  # large
model drum at -3 0 0  solid none
model lost at 0 3 0
entity door  name hall
model drum at 0 -3 0  turn 90  solid box  entity hall
";
    let mut project = project("models", MODELS);
    let folder = project.workspace.join("game/models");
    fs::create_dir_all(&folder).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(folder.join("drum.glb"), drum).unwrap();
    let assets = json!({ "folder": "game", "kind": "model" });
    let assets = project.run("list-assets", assets);
    let drum = &assets["assets"][0];
    let corner = |name: &str| -> [f64; 3] { serde_json::from_value(drum[name].clone()).unwrap() };
    let (min, max) = (corner("min"), corner("max"));
    let is_near = |a: &Value, b: f64| (a.as_f64().unwrap() - b).abs() < 2e-3;

    let list = project.run("list-things", input(json!({ "details": true })));
    let things = &list["things"];
    let large = &things[2];
    assert_eq!(
        (&large["line"], &large["kind"]),
        (&4.into(), &"model".into())
    );
    assert_eq!(
        large["values"],
        json!({ "model": "drum", "at": "3 0 0", "scale": "2" })
    );
    assert_eq!(large["defaults"]["solid"], "hull");
    for i in 0..3 {
        assert!(
            is_near(&large["size"][i], 2.0 * (max[i] - min[i])),
            "{large}"
        );
        let at = [3.0, 0.0, 0.0][i];
        assert!(
            is_near(&large["bounds"][0][i], at + 2.0 * min[i]),
            "{large}"
        );
    }
    // Its file is missing, so nobody knows more than its place.
    assert_eq!(things[4]["middle"], json!([0.0, 3.0, 0.0]));
    assert!(things[4].get("size").is_none());
    assert_eq!(things[5]["shapes"], json!([8]));
    assert_eq!(things[5]["size"][2], things[3]["size"][2]);
    assert_eq!(things[6]["entity"]["name"], "hall");

    let mut find = |filter| lines(&project.run("list-things", input(filter)));
    assert_eq!(find(json!({ "kind": "model" })), [4, 5, 6, 8]);
    assert_eq!(find(json!({ "kind": "shape" })), [3]);
    assert_eq!(find(json!({ "belongs_to": "hall" })), [8]);

    let mut find = |question| project.run("find-in-map", input(question));
    let high = (max[2] - min[2]) / 2.0;
    let along = json!({ "from": [-8, 0, high], "direction": [1, 0, 0] });
    let hits = find(along)["hits"].take();
    let hits = hits.as_array().unwrap();
    assert_eq!(hits.len(), 2, "{hits:?}");
    for (hit, (line, is_solid)) in hits.iter().zip([(5, false), (4, true)]) {
        assert_eq!(
            (&hit["line"], &hit["is_solid"]),
            (&line.into(), &is_solid.into())
        );
        assert!(hit.get("material").is_none() && hit.get("side").is_none());
    }
    // Players bump into its corner, but nobody sees anything there.
    let beside = [-0.98 * max[0], -3.0 - 0.98 * max[1], 5.0];
    let past = find(json!({ "from": beside, "direction": [0, 0, -1] }));
    assert_eq!(lines(&json!({ "things": past["hits"] })), [3], "{past}");
    let inside = find(json!({ "at": [0, -3, high] }));
    assert_eq!(inside["contains"][0]["line"], 8, "{inside}");
    assert_eq!(inside["contains"].as_array().unwrap().len(), 1);
    assert_eq!(inside["standing"], "blocked");
    assert_eq!(find(json!({ "at": [-3, 0, 0] }))["standing"], "fits");
    let boxed = find(json!({ "box": [[2, -1, 0.1], [4, 1, 1]] }));
    assert_eq!(lines(&boxed), [4]);
}

#[test]
fn questions_without_an_answer_are_refused() {
    let mut project = project("refused", MAP);
    for wrong in [
        json!({}),
        json!({ "at": [0, 0, 0], "box": [[0, 0, 0], [1, 1, 1]] }),
        json!({ "at": [0, 0, 0], "toward": [0, 0, 1] }),
        json!({ "from": [0, 0, 0] }),
        json!({ "from": [0, 0, 0], "toward": [1, 0, 0], "direction": [1, 0, 0] }),
        json!({ "from": [1, 0, 0], "toward": [1, 0, 0] }),
        json!({ "from": [1, 0, 0], "direction": [0, 0, 0] }),
        json!({ "from": [1, 0, 0], "direction": [1e300, 0, 0] }),
        json!({ "at": [0, 1001, 0] }),
        json!({ "at": [0, -1e300, 0] }),
        json!({ "box": [[0, 0, 0], [1, 1, 5000]] }),
    ] {
        refused(&mut project, "find-in-map", wrong);
    }
}

/// As many shapes as a map can have, with everything in one place.
#[test]
fn a_large_map_gives_short_answers() {
    let shapes = "cylinder min 0 0 0  max 1 1 1  turn 10  texture wall\n".repeat(400);
    let relays = "entity relay  name a  target a\n".repeat(400);
    let mut project = project("large", &format!("{MAP}{shapes}{relays}"));
    let list = project.run("list-things", input(json!({ "type": "relay" })));
    assert_eq!(list["count"], 400);
    let first = &list["things"][0];
    assert_eq!(first["linked_from"].as_array().unwrap().len(), 100);
    assert!(first["left_out"].as_u64().unwrap() >= 300, "{first}");
    assert!(list.to_string().len() < 1_000_000);
    let listed = list["things"].as_array().unwrap().len();
    assert_eq!(list["next"], listed);
    let wanted = json!({ "box": [[0.4, 0.4, 0.4], [0.6, 0.6, 0.6]] });
    let found = project.run("find-in-map", input(wanted));
    assert_eq!(lines(&found).len(), 200);
    // The water is there too.
    assert_eq!(found["left_out"], 201);
}
