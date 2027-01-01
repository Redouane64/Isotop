// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models that a map places are selected and changed with the mouse, as shapes are.

mod editor;

use editor::*;
use platform_api::{Event, Key};
use render_api::Image;
use std::fs;

const FLOOR: &str = "isotope-map 1
spawn at -3 0 0  facing 0
box min -4 -3 -0.5  max 4 3 0  texture concrete
";
const WORLD: [u8; 3] = [158, 162, 170];
const ENTITY: [u8; 3] = [80, 170, 255];
const SELECTED: [u8; 3] = [255, 135, 50];
const BROKEN: [u8; 3] = [255, 100, 90];

/// A project whose map can place `models/drum.glb`, which is 0.6 m wide and 0.88 m high.
fn project(test: &str, models: &str) -> Project {
    let project = Project::with_map(test, &format!("{FLOOR}{models}"));
    let folder = project.workspace.join("game/models");
    fs::create_dir_all(&folder).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(folder.join("drum.glb"), drum).unwrap();
    project
}

fn count(image: &Image, [left, top, right, bottom]: [usize; 4], color: [u8; 3]) -> usize {
    let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
    let is_near = |&(x, y): &(usize, usize)| {
        let i = (y * image.width as usize + x) * 4;
        (0..3).all(|c| image.rgba[i + c].abs_diff(color[c]) < 30)
    };
    places.filter(is_near).count()
}

/// Around a point of the view from above.
fn around([x, y]: [f32; 2], size: f32) -> [usize; 4] {
    [x - size, y - size, x + size, y + size].map(|n| n as usize)
}

#[test]
fn a_model_is_moved_turned_scaled_copied_and_deleted_with_the_mouse() {
    let mut project = project("model-change", "model drum at 0 0 0  scale 2  # red\n");
    let mut events = menu(3, "View", "2D views");
    events.extend(left(10, on("Select")));
    // Its handles are in front of its middle.
    events.extend(press(13, Key::Letter('Q')));
    let up = |p| above(p, true);
    events.extend(drag(
        15,
        above([0.3, 0.3], false),
        above([1.3, -0.7], false),
    ));
    events.extend(left(25, on("Turn by 15°")));
    events.extend(left(29, on("90°")));
    events.extend(left(35, on("Left 90°")));
    // A drag of the cube in the middle makes all of it larger or smaller.
    events.extend(press(53, Key::Letter('R')));
    events.extend(drag(55, up([1.0, -1.0]), up([1.7, -0.3])));
    events.extend(left(75, on("Copy")));
    events.extend(press(95, Key::Delete));
    let maps = project.maps_at(&[34, 50, 74, 94, 110], events, "model-change");
    let line = |map: usize| maps[map].lines().nth(3).unwrap();
    assert_eq!(line(0), "model drum at 1 -1 0  scale 2  # red");
    assert_eq!(line(1), "model drum at 1 -1 0  scale 2  turn 90  # red");
    let (start, end) = ("model drum at 1 -1 0  scale ", "  turn 90  # red");
    let scale = line(2).strip_prefix(start).unwrap();
    let scale: f32 = scale.strip_suffix(end).unwrap().parse().unwrap();
    assert!(scale > 2.1, "{scale}");
    let copy = maps[3].lines().nth(4).unwrap();
    assert!(copy.starts_with("model drum at "), "{copy}");
    assert_eq!(maps[3].lines().count(), 5);
    assert_eq!(maps[4], maps[2]);
}

#[test]
fn a_model_and_a_box_become_a_group_and_a_door() {
    let things = "box min -2 1 0  max -1 2 1  texture crate\nmodel drum at 1 1 0  scale 2\n";
    let mut project = project("model-door", things);
    let mut events = menu(3, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(15, above([-1.2, 1.8], false)));
    events.push((20, key(Key::Shift, true)));
    events.extend(left(21, above([1.3, 1.3], false)));
    events.push((25, key(Key::Shift, false)));
    events.extend(left(30, on("More")));
    events.extend(left(35, on("Name of a group")));
    events.extend("desk".chars().map(|c| (39, Event::Typed(c))));
    events.extend(left(41, on("Save group")));
    events.extend(left(60, on("Make entity")));
    events.extend(left(65, on("door")));
    let maps = project.maps_at(&[59, 90], events, "model-door");
    let group = project.workspace.join("game/groups/desk.group");
    let group = fs::read_to_string(group).unwrap();
    assert!(group.contains("\nmodel drum at "), "{group}");
    assert!(
        maps[1].contains("\nentity door  name door-1"),
        "{}",
        maps[1]
    );
    let owned = "model drum at 1 1 0  scale 2  entity door-1";
    assert!(maps[1].contains(owned), "{}", maps[1]);
}

#[test]
fn models_have_outlines_in_the_2d_views_and_rows_in_the_list() {
    const ROW: &str = "model drum, line 4";
    let things = "model drum at 0 0 0  scale 2\nentity door  name hall\n\
        model drum at 2 0 0  scale 2  solid none  entity hall\n";
    let mut project = project("model-views", things);
    let mut events = menu(3, "View", "2D views");
    events.extend(left(20, on(ROW)));
    events.extend(left(35, on("Select")));
    events.extend(left(45, above([2.4, 0.4], false)));
    // Its row is closed at first.
    events.extend(left(50, on("Inside of door hall")));
    let (mut pictures, mut rows) = (Vec::new(), Vec::new());
    project.open(60, events, |_, frame, editor| {
        if [19, 44, 59].contains(&frame) {
            pictures.push(picture(editor));
            let texts = ["Models (1)", ROW, "model drum, line 6"];
            rows.push(texts.map(|text| editor.place_of(text).is_ok()));
        }
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, image) in pictures.iter().enumerate() {
            save(image, &format!("{folder}/model-views-{i}.png"));
        }
    }
    let [first, second] = [[0.0, 0.0], [2.0, 0.0]].map(|p| around(above(p, false), 46.0));
    let [start, chosen, owned] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert!(count(start, first, WORLD) > 30);
    assert!(count(start, second, ENTITY) > 100);
    assert_eq!(count(start, first, SELECTED), 0);
    assert!(count(chosen, first, SELECTED) > 100);
    assert!(count(owned, second, SELECTED) > 100);
    assert_eq!(count(owned, first, SELECTED), 0);
    assert_eq!(
        rows,
        [[true, true, false], [true, true, false], [true, true, true]]
    );
}

#[test]
fn a_model_without_a_file_has_a_mark_that_can_be_selected() {
    let mut project = project("model-lost", "model lost at 2 0 1.6\n");
    let mut events = menu(3, "View", "2D views");
    events.extend(menu(18, "View", "2D views"));
    // Straight ahead of the player start.
    events.extend(left(35, [640.0, 360.0]));
    let mut pictures = Vec::new();
    let mut has_row = false;
    project.open(50, events, |_, frame, editor| {
        if [17, 34, 49].contains(&frame) {
            pictures.push(picture(editor));
            has_row = editor.place_of("model lost, line 4").is_ok();
        }
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, image) in pictures.iter().enumerate() {
            save(image, &format!("{folder}/model-lost-{i}.png"));
        }
    }
    // It is above what the view from the right shows.
    for view in [ABOVE, FRONT] {
        assert!(count(&pictures[0], view, BROKEN) > 30);
    }
    let mark = around([640.0, 360.0], 30.0);
    assert!(count(&pictures[1], mark, BROKEN) > 30);
    assert_eq!(count(&pictures[1], mark, SELECTED), 0);
    assert!(count(&pictures[2], mark, SELECTED) > 30);
    assert!(has_row);
}
