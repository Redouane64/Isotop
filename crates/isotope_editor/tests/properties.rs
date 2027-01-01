// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel Properties shows and changes whatever is selected. `lights.rs` and
//! `window.rs` have more about lights and entities.

mod editor;

use editor::*;
use platform_api::{Event, Key};
use serde_json::json;

const ROOM: &str = "isotope-map 1
ambient 90 90 90
sun direction -0.5 0.55 -0.75  brightness 2
spawn at 0 -2.5 0
box min -4 -3 -0.5  max 4 3 0  texture tiles
box min -2 0 0  max -1 1 1  texture metal  on +x concrete
light at 0 0 2  radius 6   # a lamp
entity door  name hall  move \"0 0 2\"
box min 2 0 0  max 3 0.2 2  texture metal  entity hall
";

fn select(at: u32, p: [f32; 2]) -> Vec<(u32, Event)> {
    left(at, above(p, false))
}

fn start() -> Vec<(u32, Event)> {
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Select")));
    events
}

/// Adds those with Shift to what is selected.
fn select_more(at: u32, places: &[[f32; 2]]) -> Vec<(u32, Event)> {
    let mut events = vec![(at, key(Key::Shift, true))];
    let mut end = at + 1;
    for p in places {
        events.extend(select(end, *p));
        end += 8;
    }
    events.push((end, key(Key::Shift, false)));
    events
}

const BOX: [f32; 2] = [-1.5, 0.5];
const LAMP: [f32; 2] = [0.0, 0.0];
const DOOR: [f32; 2] = [2.5, 0.1];

/// How often it can be undone.
fn steps(project: &mut Project) -> u64 {
    let which = json!({ "folder": "game", "map": "maps/test.map" });
    let mut steps = 0;
    while project.map() != ROOM {
        project.run("undo-map", which.clone());
        steps += 1;
    }
    steps
}

/// Plays the events, and returns the map at the end and what was refused.
fn play(project: &mut Project, events: Vec<(u32, Event)>, name: &str) -> (String, String) {
    let last = events.iter().map(|(at, _)| *at).max().unwrap() + 15;
    let mut refused = String::new();
    project.open(last + 1, events, |_, frame, editor| {
        if frame == last {
            refused = editor.refused().unwrap_or_default().into();
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&picture(editor), &format!("{folder}/{name}.png"));
            }
        }
    });
    (project.map(), refused)
}

#[test]
fn a_box_and_one_of_its_sides_are_changed() {
    let mut project = Project::with_map("properties-box", ROOM);
    let mut events = start();
    events.extend(select(20, BOX));
    events.extend(write(30, on("max: Z"), "2.5"));
    events.extend(press(38, Key::Enter));
    // Both groups above the sides, whose rows are closed at first.
    events.extend(left(45, on("Place rows")));
    events.extend(left(55, on("Look rows")));
    events.extend(left(65, on("Sides rows")));
    events.extend(write(75, on("+x tile: value"), "0.5"));
    events.extend(press(83, Key::Enter));
    let (map, refused) = play(&mut project, events, "box");
    let new = "box min -2 0 0  max -1 1 2.5  texture metal  on +x concrete  tile-on +x 0.5";
    let old = "box min -2 0 0  max -1 1 1  texture metal  on +x concrete";
    assert_eq!(map, ROOM.replace(old, new));
    assert_eq!(refused, "");
    assert_eq!(steps(&mut project), 2);
}

#[test]
fn a_shape_leads_to_its_entity() {
    let mut project = Project::with_map("properties-owner", ROOM);
    let mut events = start();
    events.extend(select(20, DOOR));
    let mut found = Vec::new();
    events.extend(left(30, on("Go to door hall")));
    project.open(40, events, |_, frame, editor| {
        if [29, 39].contains(&frame) {
            found.push(["max: Z", "speed: value"].map(|row| editor.place_of(row).is_ok()));
        }
    });
    assert_eq!(found, [[true, false], [false, true]]);
}

#[test]
fn a_value_that_makes_no_sense_stays_with_the_reason() {
    let mut project = Project::with_map("properties-refused", ROOM);
    let mut events = start();
    events.extend(select(20, BOX));
    // Below `min`.
    events.extend(write(30, on("max: Z"), "-3"));
    events.extend(press(38, Key::Enter));
    let mut reasons = Vec::new();
    project.open(60, events, |project, frame, editor| {
        if frame == 59 {
            let missing = editor.place_of("no such text").unwrap_err();
            assert!(missing.contains("max: Z"), "{missing}");
            reasons.push(missing.contains("min must be"));
            eprintln!("{missing}");
            assert_eq!(project.map(), ROOM);
        }
    });
    assert_eq!(reasons, [true]);
}

#[test]
fn what_someone_typed_for_a_lamp_moves_along_with_it() {
    let mut project = Project::with_map("properties-dragged", ROOM);
    let mut events = start();
    events.extend(select(20, LAMP));
    events.extend(left(28, on("Place rows")));
    // Without Enter.
    events.extend(write(35, on("brightness: value"), "7"));
    events.extend(drag(45, above(LAMP, false), above([1.0, -1.0], false)));
    let (map, refused) = play(&mut project, events, "dragged");
    assert_eq!(refused, "");
    let line = "light at 1 -1 2  radius 6  brightness 7   # a lamp";
    assert_eq!(
        map,
        ROOM.replace("light at 0 0 2  radius 6   # a lamp", line)
    );
    // The value, and then the place.
    assert_eq!(steps(&mut project), 2);
}

#[test]
fn a_mistake_is_named_if_something_else_is_selected() {
    let mut project = Project::with_map("properties-mistake", ROOM);
    let mut events = start();
    events.extend(select(20, LAMP));
    events.extend(left(28, on("Place rows")));
    events.extend(write(35, on("brightness: value"), "much"));
    events.extend(select(45, BOX));
    let (map, refused) = play(&mut project, events, "mistake");
    assert_eq!(map, ROOM);
    assert!(
        refused.contains("light in line 7") && refused.contains("much"),
        "{refused}"
    );
}

#[test]
fn a_change_goes_to_everything_that_is_selected() {
    let mut project = Project::with_map("properties-several", ROOM);
    let mut events = start();
    events.extend(select(20, BOX));
    events.extend(select_more(28, &[DOOR]));
    // Both have it, but not the same.
    events.extend(write(50, on("max: Z"), "2.5"));
    events.extend(press(58, Key::Enter));
    let (map, refused) = play(&mut project, events, "several");
    assert_eq!(refused, "");
    let expected = ROOM
        .replace("max -1 1 1", "max -1 1 2.5")
        .replace("max 3 0.2 2", "max 3 0.2 2.5");
    assert_eq!(map, expected);
    assert_eq!(steps(&mut project), 1);
}

#[test]
fn different_things_share_only_the_rows_that_all_of_them_have() {
    let mut project = Project::with_map("properties-kinds", ROOM);
    let mut events = start();
    events.extend(select(20, BOX));
    let more = select_more(28, &[DOOR, LAMP]);
    events.extend(more.iter().cloned());
    let rows = [
        "3 things selected",
        "max: X",
        "texture: value",
        "radius: value",
    ];
    let mut found = Vec::new();
    let mut event_frames = vec![27, 36, 60];
    project.open(61, events, |_, frame, editor| {
        if event_frames.first() == Some(&frame) {
            event_frames.remove(0);
            found.push(rows.map(|row| editor.place_of(row).is_ok()));
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&picture(editor), &format!("{folder}/kinds-{frame}.png"));
            }
        }
    });
    let [one, two, three] = found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(one, [false, true, true, false]);
    assert_eq!(two, [false, true, true, false]);
    // A lamp has neither.
    assert_eq!(three, [true, false, false, false]);
}

#[test]
fn each_kind_of_thing_has_its_rows() {
    let mut project = Project::with_map("properties-looks", ROOM);
    for (name, on_what, row) in [
        ("look-door", "door hall", "name: value"),
        ("look-sun", "Sun", "compass: value"),
        ("look-start", "player start 1", "facing: value"),
    ] {
        let mut events = menu(2, "View", "2D views");
        if !on_what.starts_with("door") {
            // So that the others come into view.
            events.extend(left(10, on("door (1)")));
            events.extend(left(15, on("Lights (1)")));
        }
        events.extend(left(20, on(on_what)));
        let mut is_there = false;
        project.open(30, events, |_, frame, editor| {
            if frame == 29 {
                is_there = editor.place_of(row).is_ok();
                if let Ok(folder) = std::env::var("PICTURES") {
                    save(&picture(editor), &format!("{folder}/{name}.png"));
                }
            }
        });
        assert!(is_there, "{name}");
    }
}

#[test]
fn shapes_and_links_follow_a_new_name() {
    let text = format!("{ROOM}entity button  name bell  target \"hall bell\"\n");
    let mut project = Project::with_map("properties-name", &text);
    let mut events = left(5, on("door hall"));
    events.extend(write(15, on("name: value"), "gate"));
    events.extend(press(23, Key::Enter));
    // It is still selected.
    events.extend(write(35, on("wait: value"), "7"));
    events.extend(press(43, Key::Enter));
    let (map, refused) = play(&mut project, events, "name");
    assert_eq!(refused, "");
    let expected = text
        .replace(
            "name hall  move \"0 0 2\"",
            "name gate  move \"0 0 2\"  wait 7",
        )
        .replace("entity hall", "entity gate")
        .replace("\"hall bell\"", "\"gate bell\"");
    assert_eq!(map, expected);
    project.run(
        "undo-map",
        json!({ "folder": "game", "map": "maps/test.map" }),
    );
    project.run(
        "undo-map",
        json!({ "folder": "game", "map": "maps/test.map" }),
    );
    assert_eq!(project.map(), text);
}

/// Where the panels were before Properties got a column of its own. The list of entities is
/// a bit higher here, as if someone had moved it, so that the window keeps this.
const OLD_PLACES: &str = "closed = []
window = { row = [
    { size = 0.18, part = { column = [
        { size = 0.12, part = { tabs = { open = \"Maps\", panels = [\"Maps\"] } } },
        { size = 0.38, part = { tabs = { open = \"Entities\", panels = [\"Entities\"] } } },
        { size = 0.5, part = { tabs = { open = \"Properties\", panels = [\"Properties\"] } } },
    ] } },
    { size = 0.82, part = \"map\" },
] }
";

#[test]
fn at_least_twice_as_many_rows_are_seen_as_below_the_list_of_entities() {
    let mut project = Project::with_map("properties-rows", &format!("{ROOM}entity desk\n"));
    let mut script = String::from("entity_type(\"desk\", \"Has many drawers\")\n");
    for i in 0..32 {
        script += &format!("property(\"drawer_{i}\", {i}, \"What is in it\")\n");
    }
    project.write_file("scripts/desk.luau", &script);
    let mut rows = |kept: Option<&str>, name: &str| {
        if let Some(kept) = kept {
            project.write_file(".isotope/window-layout.toml", kept);
        }
        let mut events = left(5, on("door (1)"));
        events.extend(left(10, on("desk unnamed 1")));
        let mut seen = 0;
        project.open(20, events, |_, frame, editor| {
            if frame == 19 {
                let is_seen = |i: &usize| {
                    let place = editor.place_of(&format!("drawer_{i}: value"));
                    // Those further down are there too, but below the panel.
                    place.is_ok_and(|[_, y]| y < PROPERTIES[3] as f32)
                };
                seen = (0..32).filter(is_seen).count();
                if let Ok(folder) = std::env::var("PICTURES") {
                    save(&picture(editor), &format!("{folder}/rows-{name}.png"));
                }
            }
        });
        seen
    };
    let new = rows(None, "new");
    let old = rows(Some(OLD_PLACES), "old");
    println!("{old} rows before, {new} now");
    assert!(old > 3 && new >= 2 * old, "{old} before, {new} now");
    assert!(new < 32, "all of them fit, so this test shows nothing");
}
