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
const LADDER: [u8; 3] = [70, 205, 195];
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
    let mut pictures = Vec::new();
    project.open(12, Vec::new(), |_, frame, editor| {
        if frame == 11 {
            pictures.push(picture(editor));
        }
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        save(&pictures[0], &format!("{folder}/marks-shown.png"));
    }
    let see = |at: [f32; 3], color| count(&pictures[0], around(on_screen(at.into())), color);
    // The light has its own colour, and the bell the one of sounds.
    assert!(see([6.0, -1.5, 2.5], [255, 0, 255]) > 30);
    assert!(see([6.0, 0.4, 1.0], [200, 140, 255]) > 30);
    assert!(see([6.0, -3.0, 0.5], [95, 215, 120]) > 30);
    // Areas also have an outline.
    for color in [AREA, LADDER] {
        assert!(count(&pictures[0], VIEW, color) > 100);
    }
}
