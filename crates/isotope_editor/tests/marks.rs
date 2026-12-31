// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The marks of what players never see.

mod editor;

use editor::*;
use editor_api::Thing;
use game_client::scene::camera;
use glam::Vec3;
use map_api::Map;
use physics_api::PlayerState;
use render_api::Image;
use std::fs;
use std::path::Path;

const AREA: [u8; 3] = [80, 170, 255];
const SELECTED: [u8; 3] = [255, 135, 50];
const LADDER: [u8; 3] = [70, 205, 195];
/// The panel with the properties.
const PROPERTIES: [usize; 4] = [0, 405, 230, 690];
/// The row of the first entity in the list.
const FIRST_ROW: [usize; 4] = [6, 214, 226, 236];
/// The 3D view, without the panels and bars around it.
const VIEW: [usize; 4] = [240, 70, 1280, 680];

/// A light, a trigger, a player start, a ladder and the thing of a script, all in front
/// of the first player start.
const ROOM: &str = "isotope-map 1
ambient 90 90 90
sun direction 1 -1 -1  color 255 226 180
spawn at 0 0 0  facing 0
box min -4 -8 -0.5  max 16 8 0  texture tiles
light at 6 -1.5 2.5  color 255 0 255  radius 4
entity trigger  name zone  min \"7 1 0.5\"  max \"9 3 2\"
spawn at 6 -3 0.5  facing 90
ladder min 8 -1 0  max 8.5 0 3  facing 0
entity bell  name ding  origin \"6 0.4 1\"
entity relay  name nowhere
";
const BELL: &str = "entity_type(\"bell\", \"Rings\")
property(\"origin\", vector.create(0, 0, 0), \"Where it is\")
property(\"sound\", \"ding\", \"What it plays\")
";

fn project(test: &str) -> Project {
    let project = Project::with_map(test, ROOM);
    let scripts = project.workspace.join("game/scripts");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(scripts.join("bell.luau"), BELL).unwrap();
    project
}

/// Where the window shows a point while the camera is at the first player start.
fn on_screen(p: Vec3) -> [f32; 2] {
    let (width, height) = (1280.0, 720.0);
    let eye = Vec3::Z * PlayerState::at(Vec3::ZERO).eye_height();
    let [forward, right, up] = camera(eye, 0.0, 0.0).rays(width / height);
    let way = p - eye;
    let across = |edge: Vec3| way.dot(edge) / edge.length_squared() / way.dot(forward);
    let half = [width / 2.0, height / 2.0];
    [
        half[0] * (1.0 + across(right)),
        half[1] * (1.0 - across(up)),
    ]
}

/// Clicks once, waits, and returns the picture from before and after that.
fn pictures(project: &mut Project, at: [f32; 2], name: &str) -> [Image; 2] {
    let mut pictures = Vec::new();
    project.open(20, left(10, at), |_, frame, editor| {
        if [9, 19].contains(&frame) {
            pictures.push(picture(editor));
        }
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, image) in pictures.iter().enumerate() {
            save(image, &format!("{folder}/{name}-{i}.png"));
        }
    }
    pictures.try_into().ok().unwrap()
}

fn count(image: &Image, [left, top, right, bottom]: [usize; 4], color: [u8; 3]) -> usize {
    let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
    let is_near = |&(x, y): &(usize, usize)| {
        let i = (y * image.width as usize + x) * 4;
        (0..3).all(|c| image.rgba[i + c].abs_diff(color[c]) < 30)
    };
    places.filter(is_near).count()
}

fn around([x, y]: [f32; 2]) -> [usize; 4] {
    [x - 16.0, y - 16.0, x + 16.0, y + 16.0].map(|n| n as usize)
}

fn example(name: &str) -> (Map, String) {
    let file = format!("../../examples/{name}/maps/start.map");
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
    (map_text::parse(text.as_bytes()).unwrap(), text)
}

#[test]
fn everything_with_a_place_and_no_shape_has_a_mark() {
    for name in ["test-level", "crossfire"] {
        let (map, text) = example(name);
        let marks = editor_api::marks(&map);
        let mut expected = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let has_mark = match line.split_whitespace().next() {
                Some("light" | "spawn") => true,
                Some("entity") => line.contains(" origin ") || line.contains(" min "),
                _ => false,
            };
            expected.extend(has_mark.then_some(i + 1));
        }
        let mut found: Vec<_> = marks.iter().filter_map(|mark| mark.line).collect();
        found.sort_unstable();
        assert_eq!(found, expected, "{name}");
        let count = |is_it: fn(&Thing) -> bool| marks.iter().filter(|m| is_it(&m.thing)).count();
        let ladders = text.lines().filter(|line| line.starts_with("ladder "));
        assert_eq!(count(|t| matches!(t, Thing::Ladder(_))), ladders.count());
        let suns = text.lines().filter(|line| line.starts_with("sun "));
        assert_eq!(count(|t| *t == Thing::Sun), suns.count());
    }
}

#[test]
fn a_type_of_a_script_and_all_others_are_shown_without_a_tool() {
    let mut project = project("marks-shown");
    let [picture, _] = pictures(&mut project, [700.0, 650.0], "marks-shown");
    let see = |at: [f32; 3], color| count(&picture, around(on_screen(at.into())), color);
    // The light has its own colour, and the bell the one of sounds.
    assert!(see([6.0, -1.5, 2.5], [255, 0, 255]) > 30);
    assert!(see([6.0, 0.4, 1.0], [200, 140, 255]) > 30);
    assert!(see([6.0, -3.0, 0.5], [95, 215, 120]) > 30);
    // Areas also have an outline.
    for color in [AREA, LADDER] {
        assert!(count(&picture, VIEW, color) > 100);
    }
}

#[test]
fn a_click_on_a_mark_selects_it_without_a_tool() {
    let mut project = project("marks-select");
    let ring = |image: &Image, at| count(image, around(at), SELECTED);
    let text = |image: &Image| count(image, PROPERTIES, [200, 200, 200]);
    let chosen_row = |image: &Image| count(image, FIRST_ROW, [0, 92, 128]);

    let light = on_screen(Vec3::new(6.0, -1.5, 2.5));
    let [before, after] = pictures(&mut project, light, "marks-light");
    assert_eq!(count(&before, VIEW, SELECTED), 0);
    assert!(ring(&after, light) > 30);
    // Its colour, in the panel.
    assert!(count(&after, PROPERTIES, [255, 0, 255]) > 100);

    let start = on_screen(Vec3::new(6.0, -3.0, 0.5));
    let [before, after] = pictures(&mut project, start, "marks-start");
    assert!(ring(&after, start) > 30);
    assert!(text(&after) > text(&before) + 50);

    let middle = on_screen(Vec3::new(8.0, 2.0, 1.25));
    let edge = on_screen(Vec3::new(7.0, 1.6, 2.0));
    for (at, name) in [(middle, "marks-area"), (edge, "marks-edge")] {
        let [before, after] = pictures(&mut project, at, name);
        assert!(ring(&after, middle) > 30);
        assert!(text(&after) > text(&before) + 50);
        assert_eq!(chosen_row(&before), 0);
        assert!(chosen_row(&after) > 500, "{}", chosen_row(&after));
    }
    // Inside of the area, away from its lines and its mark.
    let inside = on_screen(Vec3::new(7.0, 1.8, 0.9));
    let [_, after] = pictures(&mut project, inside, "marks-inside");
    assert_eq!(count(&after, VIEW, SELECTED), 0);
}

#[test]
fn what_is_selected_stays_so_while_the_map_changes() {
    let mut project = project("marks-follow");
    let light = on_screen(Vec3::new(6.0, -1.5, 2.5));
    let mut last = None;
    project.open(60, left(10, light), |project, frame, editor| {
        if frame == 20 {
            let map = project.map().replace("light", "# a lamp\nlight");
            project.write_map(&map);
        }
        if frame == 59 {
            last = Some(picture(editor));
        }
    });
    let last = last.unwrap();
    assert!(count(&last, around(light), SELECTED) > 30);
    assert!(count(&last, PROPERTIES, [255, 0, 255]) > 100);
}

#[test]
fn one_switch_hides_all_marks_and_another_one_kind_also_after_a_restart() {
    const PANELS: [f32; 2] = [596.0, 14.0];
    /// Of the menu with the switches: its button, the first one, and that of lights.
    const INVISIBLE: [f32; 2] = [640.0, 184.0];
    const ALL: [f32; 2] = [800.0, 184.0];
    const LIGHTS: [f32; 2] = [800.0, 218.0];
    const COLORS: [[u8; 3]; 4] = [[255, 0, 255], [95, 215, 120], AREA, LADDER];
    let mut project = project("marks-hide");
    let mut switch = |at, name| {
        let mut events = left(5, PANELS);
        events.extend(left(10, INVISIBLE));
        events.extend(left(15, at));
        events.extend(left(20, [900.0, 650.0]));
        project.maps_at(&[19, 40], events, name);
        let mut last = None;
        project.open(12, Vec::new(), |_, frame, editor| {
            if frame == 11 {
                last = Some(picture(editor));
            }
        });
        COLORS.map(|color| count(last.as_ref().unwrap(), VIEW, color) > 30)
    };
    assert_eq!(switch(ALL, "marks-all"), [false; 4]);
    assert_eq!(switch(ALL, "marks-again"), [true; 4]);
    assert_eq!(switch(LIGHTS, "marks-lights"), [false, true, true, true]);
}
