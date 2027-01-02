// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The marks of what players never see.

mod editor;

use editor::*;
use editor_api::Thing;
use game_client::scene::camera;
use glam::Vec3;
use physics_api::PlayerState;
use render_api::Image;
use std::fs;

const AREA: [u8; 3] = [80, 170, 255];
const SELECTED: [u8; 3] = [255, 135, 50];
const LADDER: [u8; 3] = [70, 205, 195];
const FORCE: [u8; 3] = [190, 235, 60];
/// The list of entities.
const LIST: [usize; 4] = [6, ENTITIES as usize + 56, 226, 665];
/// The 3D view, without the panels and bars around it.
const VIEW: [usize; 4] = [240, TOP as usize + 6, 1020, 660];

/// A light, a trigger, a player start, a ladder, a conveyor and the thing of a script, all in front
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
force min 7 3 0  max 9 4 1  carry 0 1.5 0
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

#[test]
fn everything_with_a_place_and_no_shape_has_a_mark() {
    let map = map_text::parse(ROOM.as_bytes()).unwrap();
    let marks = editor_api::marks(&map);
    let mut expected = Vec::new();
    for (i, line) in ROOM.lines().enumerate() {
        let has_mark = match line.split_whitespace().next() {
            Some("light" | "spawn" | "ladder" | "force") => true,
            Some("entity") => line.contains(" origin ") || line.contains(" min "),
            _ => false,
        };
        expected.extend(has_mark.then_some(i + 1));
    }
    assert_eq!(expected.len(), 7);
    let mut found: Vec<_> = marks.iter().filter_map(|mark| mark.line).collect();
    found.sort_unstable();
    assert_eq!(found, expected);
    let count = |is_it: fn(&Thing) -> bool| marks.iter().filter(|m| is_it(&m.thing)).count();
    assert_eq!(count(|t| matches!(t, Thing::Ladder(_))), 1);
    assert_eq!(count(|t| matches!(t, Thing::Force(_))), 1);
    assert_eq!(count(|t| *t == Thing::Sun), 1);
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
    for color in [AREA, LADDER, FORCE] {
        assert!(count(&picture, VIEW, color) > 100);
    }
}

#[test]
fn a_click_on_a_mark_selects_it_without_a_tool() {
    let mut project = project("marks-select");
    let ring = |image: &Image, at| count(image, around(at), SELECTED);
    let text = |image: &Image| count(image, PROPERTIES, [200, 200, 200]);
    let chosen_row = |image: &Image| count(image, LIST, [0, 92, 128]);

    let light = on_screen(Vec3::new(6.0, -1.5, 2.5));
    let [before, after] = pictures(&mut project, light, "marks-light");
    assert_eq!(count(&before, VIEW, SELECTED), 0);
    assert!(ring(&after, light) > 30);
    // Its colour, in the panel.
    assert!(count(&after, PROPERTIES, [255, 0, 255]) > 100);

    let start = on_screen(Vec3::new(6.0, -3.0, 0.5));
    let ladder = on_screen(Vec3::new(8.25, -0.5, 1.5));
    let force = on_screen(Vec3::new(8.0, 3.5, 0.5));
    for (at, name) in [
        (start, "marks-start"),
        (ladder, "marks-ladder"),
        (force, "marks-force"),
    ] {
        let [before, after] = pictures(&mut project, at, name);
        assert!(ring(&after, at) > 30);
        assert!(text(&after) > text(&before) + 50);
    }

    let middle = on_screen(Vec3::new(8.0, 2.0, 1.25));
    let edge = on_screen(Vec3::new(7.0, 1.6, 2.0));
    for (at, name) in [(middle, "marks-area"), (edge, "marks-edge")] {
        let [before, after] = pictures(&mut project, at, name);
        assert!(ring(&after, middle) > 30);
        assert!(text(&after) > text(&before) + 50);
        // Icons have a few pixels of about this colour.
        assert!(chosen_row(&before) < 50);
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
    const COLORS: [[u8; 3]; 5] = [[255, 0, 255], [95, 215, 120], AREA, LADDER, FORCE];
    let mut project = project("marks-hide");
    let mut switch = |at: &'static str, name| {
        let mut events = left(5, on("View"));
        events.extend(left(10, on("Invisible things")));
        events.extend(left(15, on(at)));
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
    assert_eq!(switch("Show marks", "marks-all"), [false; 5]);
    assert_eq!(switch("Show marks", "marks-again"), [true; 5]);
    assert_eq!(
        switch("Lights", "marks-lights"),
        [false, true, true, true, true]
    );
}

#[test]
fn unseen_shapes_show_edges_in_the_window_until_marks_are_hidden() {
    let map = "isotope-map 1
ambient 90 90 90
spawn at 0 0 0  facing 0
box min -4 -8 -0.5  max 16 8 0  texture tiles
box min 6 -1 1  max 7 1 2.5  texture tiles  unseen
box min 6 1.8 1  max 7 3.0 2.5  texture tiles
";
    let mut project = Project::with_map("marks-unseen", map);
    let cyan = |image: &Image| {
        let [left, top, right, bottom] = VIEW;
        let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
        places
            .filter(|&(x, y)| {
                let i = (y * image.width as usize + x) * 4;
                let [r, g, b] = [image.rgba[i], image.rgba[i + 1], image.rgba[i + 2]];
                b > r.saturating_add(40) && g > r.saturating_add(30)
            })
            .count()
    };
    let pixel = |image: &Image, at: [f32; 2]| {
        let i = (at[1] as usize * image.width as usize + at[0] as usize) * 4;
        [image.rgba[i], image.rgba[i + 1], image.rgba[i + 2]]
    };

    let [shown, _] = pictures(&mut project, [700.0, 650.0], "marks-unseen");
    assert!(cyan(&shown) > 100, "cyan pixels: {}", cyan(&shown));
    // The unseen shape's interior shows the sky behind it, while the drawn box covers it.
    let sky = pixel(&shown, on_screen(Vec3::new(6.0, -2.5, 2.0)));
    assert_eq!(pixel(&shown, on_screen(Vec3::new(6.0, 0.0, 2.0))), sky);
    assert_ne!(pixel(&shown, on_screen(Vec3::new(6.0, 2.4, 2.0))), sky);

    // Hiding marks hides the edges of unseen shapes too.
    let mut events = left(5, on("View"));
    events.extend(left(10, on("Invisible things")));
    events.extend(left(15, on("Show marks")));
    events.extend(left(20, [900.0, 650.0]));
    let mut hidden = None;
    project.open(30, events, |_, frame, editor| {
        if frame == 29 {
            hidden = Some(picture(editor));
        }
    });
    assert_eq!(cyan(hidden.as_ref().unwrap()), 0);
}
