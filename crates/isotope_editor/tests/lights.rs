// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lights are changed with only the window: a lamp, and the light of the world.

mod editor;

use editor::*;
use platform_api::{Event, Key};
use render_api::Image;
use serde_json::json;

/// Strong red, in the field that opens below the color.
const PICKED: [f32; 2] = [1050.0, 312.0];
/// Fields of Properties.
const BRIGHTNESS: &str = "brightness: value";

/// How far the name is from the field.
const NAME: f32 = 115.0;

const ROOM: &str = "isotope-map 1
ambient 90 90 90
spawn at 0 0 0
box min -4 -3 -0.5  max 4 3 0  texture tiles
box min -4 3 0  max 4 3.2 3  texture tiles
";
const LAMP: &str = "light  at 0 0 2\tradius 6.123456   # a lamp\n";

fn select_lamp() -> Vec<(u32, Event)> {
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(20, above([0.0, 0.0], false)));
    events
}

/// Drags the name before a field to the right by some points, and holds it for 20 frames.
fn hold(at: u32, name: &'static str, by: f32) -> Vec<(u32, Event)> {
    let mut events = left(at, beside(name, -NAME));
    let release = events.pop().unwrap().1;
    for (i, share) in [0.5, 1.0].into_iter().enumerate() {
        let [x, y] = beside(name, by * share - NAME);
        events.push((at + 2 + i as u32, Event::PointerMoved { x, y }));
    }
    events.push((at + 20, release));
    events
}

/// Every version of a map from the first to the last, by its steps.
fn undo_all(project: &mut Project) -> Vec<String> {
    let mut versions = vec![project.map()];
    loop {
        let which = json!({ "folder": "game", "map": "maps/test.map" });
        let left = project.run("undo-map", which)["can_undo"].as_u64();
        versions.insert(0, project.map());
        if left == Some(0) {
            return versions;
        }
    }
}

/// The only line that differs from the version before.
fn changed<'a>(before: &str, after: &'a str) -> &'a str {
    assert_eq!(before.lines().count(), after.lines().count());
    let lines = before.lines().zip(after.lines());
    let mut lines = lines.filter(|(before, after)| before != after);
    let (_, line) = lines.next().expect("a new line");
    assert_eq!(lines.next(), None);
    line
}

/// How many pixels of the 3D view shine red.
fn red(image: &Image) -> usize {
    let [left, top, right, bottom] = IN_3D;
    let pixels = (top..bottom).flat_map(|y| (left..right).map(move |x| (y * 1280 + x) * 4));
    let is_red = |i: &usize| image.rgba[*i] > 60 && image.rgba[*i] / 2 > image.rgba[i + 1];
    pixels.filter(is_red).count()
}

#[test]
fn a_lamp_becomes_a_colored_spotlight_that_points_at_a_wall() {
    let lamp = |rest: &str| format!("light  at 0 0 2\tradius 9 brightness 9{rest}   # a lamp");
    let text = format!("{ROOM}{}\n", lamp(""));
    let mut project = Project::with_map("spotlight", &text);
    let mut events = select_lamp();
    events.extend(left(28, on("shines: value")));
    events.extend(left(33, on("spotlight")));
    events.extend(write(40, on("toward: X"), "2"));
    // From one field to the next, before anything is written.
    events.extend(press(48, Key::Tab));
    events.push((49, Event::Typed('3')));
    events.extend(press(51, Key::Enter));
    events.extend(left(55, on("Place rows")));
    events.extend(write(60, on("cone: value"), "90"));
    events.extend(press(68, Key::Enter));
    events.extend(left(75, on("color: picker")));
    // All that the button is held for is one change.
    events.extend(drag(85, [900.0, 450.0], PICKED));
    events.extend(press(95, Key::Escape));
    events.extend(left(100, on("Place rows")));
    events.extend(left(105, on("shines: value")));
    events.extend(left(110, on("all directions")));
    let mut pictures: Vec<Image> = Vec::new();
    project.open(125, events, |_, frame, editor| {
        if [29, 104].contains(&frame) {
            pictures.push(picture(editor));
        }
        assert_eq!(editor.refused(), None, "{frame}");
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        save(&pictures[1], &format!("{folder}/spotlight.png"));
    }
    assert_eq!(red(&pictures[0]), 0);
    assert!(red(&pictures[1]) > 5000, "{}", red(&pictures[1]));
    let versions = undo_all(&mut project);
    let lines: Vec<&str> = versions
        .windows(2)
        .map(|pair| changed(&pair[0], &pair[1]))
        .collect();
    assert_eq!(versions[0], text);
    assert_eq!(lines[0], lamp("  toward 0 0 0"));
    assert_eq!(lines[1], lamp("  toward 2 3 0"));
    assert_eq!(lines[2], lamp("  toward 2 3 0  cone 90"));
    let color = map_text::option(lines[3], "color").unwrap();
    let spot = format!("  toward 2 3 0  cone 90  color {}", color.join(" "));
    assert_eq!(lines[3], lamp(&spot));
    let rgb: Vec<u8> = color.iter().map(|n| n.parse().unwrap()).collect();
    assert!(rgb[0] > 200 && rgb[1] < 60 && rgb[2] < 60, "{rgb:?}");
    assert_eq!(lines[4], lamp(&format!("  color {}", color.join(" "))));
    assert_eq!(lines.len(), 5);
}

#[test]
fn a_light_is_seen_before_the_map_changes() {
    let text = format!("{ROOM}{LAMP}");
    let mut project = Project::with_map("held", &text);
    let mut events = select_lamp();
    events.extend(left(30, on("Place rows")));
    events.extend(hold(40, BRIGHTNESS, 100.0));
    // Escape leaves it as it was.
    events.extend(hold(80, BRIGHTNESS, 100.0));
    events.extend(press(95, Key::Escape));
    // Digits that nobody sees stay.
    events.extend(left(120, on("radius: value")));
    events.extend(press(125, Key::Enter));
    let mut pictures = Vec::new();
    let mut maps = Vec::new();
    project.open(140, events, |project, frame, editor| {
        if [39, 58, 79, 94, 119, 139].contains(&frame) {
            pictures.push(picture(editor));
            maps.push(project.map());
        }
    });
    let far = |a: usize, b: usize| difference(&pictures[a], &pictures[b]);
    assert!(far(0, 1) > 2000, "{}", far(0, 1));
    assert!(far(2, 3) > 2000, "{}", far(2, 3));
    assert!(far(2, 4) < 50, "{}", far(2, 4));
    let brighter = text.replace("   # a lamp", "  brightness 3.5   # a lamp");
    assert_eq!(maps[..2], [text.clone(), text.clone()]);
    assert_eq!(maps[2..], [(); 4].map(|()| brighter.clone()));
    assert_eq!(undo_all(&mut project), [text, brighter]);
}

#[test]
fn the_sun_is_added_turned_and_removed() {
    let mut project = Project::with_map("sun", ROOM);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(13, on("+ Add a sun")));
    events.extend(hold(30, "compass: value", 32.0));
    events.extend(write(60, on("height: value"), "90"));
    events.extend(press(68, Key::Enter));
    events.extend(left(80, on("Remove")));
    let mut pictures = Vec::new();
    let mut maps = Vec::new();
    project.open(100, events, |project, frame, editor| {
        if [12, 29, 48, 59, 79, 99].contains(&frame) {
            pictures.push(picture(editor));
            maps.push(project.map());
        }
        assert_eq!(editor.refused(), None, "{frame}");
    });
    let far = |a: usize, b: usize| difference(&pictures[a], &pictures[b]);
    assert!(far(0, 1) > 2000, "{}", far(0, 1));
    assert_eq!(maps[1], maps[2], "while the button is held");
    assert!(far(1, 2) > 500, "{}", far(1, 2));
    assert!(far(3, 4) > 2000, "{}", far(3, 4));
    // Without it, everything looks as at the start.
    assert!(far(0, 5) < 50, "{}", far(0, 5));

    let versions = undo_all(&mut project);
    assert_eq!(versions.len(), 5);
    assert_eq!((&versions[0], &versions[4]), (&ROOM.into(), &ROOM.into()));
    // With the others of its kind.
    let sun = versions[1].lines().nth(2).unwrap();
    assert_eq!(versions[1].replace(&format!("{sun}\n"), ""), ROOM);
    let rest = "  color 255 226 180  brightness 2.6";
    assert_eq!(sun, format!("sun direction -0.5 0.55 -0.75{rest}"));
    let turned = changed(&versions[1], &versions[2]);
    let direction = |line| map_text::option(line, "direction").unwrap();
    let parts = direction(turned).into_iter();
    let parts: Vec<f64> = parts.map(|n| n.parse().unwrap()).collect();
    // From the south-east to the south, as high as before.
    assert!(parts[0].abs() < 0.1 && parts[1] > 0.6, "{turned}");
    assert!((parts[2] + 0.7105).abs() < 0.002, "{turned}");
    assert!(turned.ends_with(rest));
    let above = changed(&versions[2], &versions[3]);
    assert_eq!(direction(above).last(), Some(&"-1"));
}

#[test]
fn a_number_that_is_not_confirmed_does_not_keep_the_sun() {
    let text = format!("{ROOM}sun direction 0 0 -1\n");
    let mut project = Project::with_map("sun-written", &text);
    let mut events = left(10, on("Sun"));
    events.extend(write(20, on("height: value"), "80"));
    events.extend(left(35, on("Remove")));
    project.open(50, events, |_, frame, editor| {
        assert_eq!(editor.refused(), None, "{frame}");
    });
    assert_eq!(undo_all(&mut project), [&text, ROOM]);
}

#[test]
fn the_sky_gets_other_colors_and_a_picture() {
    let sky = "sky  color 100 150 200 # mild";
    let text = format!("{ROOM}{sky}\n");
    let mut project = Project::with_map("sky", &text);
    let mut events = left(10, on("Sky"));
    events.extend(left(20, on("top: value")));
    events.extend(left(30, on("texture: value")));
    events.extend("dunes".chars().map(|c| (40, Event::Typed(c))));
    events.extend(left(50, on("Use the name \"dunes\" anyway")));
    events.extend(left(70, on("texture: back")));
    project.open(85, events, |_, frame, editor| {
        assert_eq!(editor.refused(), None, "{frame}");
    });
    let versions = undo_all(&mut project);
    let top = "sky  color 100 150 200  top 100 150 200 # mild";
    assert_eq!(changed(&versions[0], &versions[1]), top);
    let dunes = "sky  color 100 150 200  top 100 150 200  texture dunes # mild";
    assert_eq!(changed(&versions[1], &versions[2]), dunes);
    assert_eq!(changed(&versions[2], &versions[3]), top);
    assert_eq!(versions.len(), 4);
}

#[test]
fn an_agent_and_a_person_change_lights_at_once() {
    let text = format!("{ROOM}{LAMP}");
    let mut project = Project::with_map("both", &text);
    let mut events = select_lamp();
    events.extend(left(30, on("Place rows")));
    events.extend(hold(40, BRIGHTNESS, 100.0));
    events.extend(hold(80, BRIGHTNESS, 100.0));
    events.extend(hold(120, BRIGHTNESS, 100.0));
    let mut seen = Vec::new();
    project.open(160, events, |project, frame, editor| match frame {
        // While the button is held: first somewhere else, then in the same lamp, and then
        // the same value of it.
        50 => {
            let lines = project.map().replace("spawn", "\nspawn");
            project.write_map(&lines);
        }
        90 => {
            let lines = project.map().replace("radius 6.123456", "radius 3");
            project.write_map(&lines);
        }
        130 => {
            let lines = project.map().replace("brightness 6", "brightness 1");
            project.write_map(&lines);
        }
        79 | 119 | 159 => {
            seen.push((project.map(), editor.refused().map(String::from)));
        }
        _ => {}
    });
    let text = text.replace("spawn", "\nspawn");
    let with = |brightness: &str| {
        let new = format!("  brightness {brightness}   # a lamp");
        text.replace("   # a lamp", &new)
    };
    assert_eq!(seen[0], (with("3.5"), None));
    let closer = |text: String| text.replace("radius 6.123456", "radius 3");
    assert_eq!(seen[1], (closer(with("6")), None));
    // Whoever comes second has to insist.
    assert_eq!(seen[2].0, closer(with("1")));
}

const DARK: &str = "isotope-map 1
ambient 2 2 2
spawn at 0 -2 0  facing 90
box min -4 -3 -0.5  max 4 3 0  texture tiles
box min -4 3 0  max 4 3.2 3  texture tiles
";
const GLOW: &str =
    "entity moving_light  name glow  origin \"0 1.5 1.5\"  color \"255 0 0\"  brightness 3\n";

#[test]
fn the_light_of_an_entity_shines_in_the_3d_view_unless_it_is_off_or_wrong() {
    let text = format!("{DARK}{GLOW}");
    let mut project = Project::with_map("glow", &text);
    let mut events = menu(2, "View", "2D views");
    events.extend(menu(12, "View", "2D views"));
    let mut counts = Vec::new();
    project.open(90, events, |project, frame, editor| {
        if [29, 49, 69, 89].contains(&frame) {
            counts.push(red(&picture(editor)));
        }
        match frame {
            30 => project.write_map(&text.replace("brightness 3", "brightness 3  on false")),
            50 => project.write_map(&text.replace("name glow", "name glow  cone 999")),
            70 => project.write_map(&text),
            _ => {}
        }
    });
    assert!(counts[0] > 5000, "{counts:?}");
    assert_eq!(counts[1..3], [0, 0]);
    assert_eq!(counts[3], counts[0]);
}

#[test]
fn the_light_of_an_entity_is_seen_while_someone_changes_it() {
    let text = format!("{DARK}{}", GLOW.replace("brightness 3", "brightness 0.1"));
    let mut project = Project::with_map("glow-held", &text);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(12, on("moving_light glow")));
    // Makes room for the field.
    events.extend(left(25, on("Place rows")));
    events.extend(left(29, on("Look rows")));
    events.extend(left(33, on("Links rows")));
    events.extend(hold(40, BRIGHTNESS, 100.0));
    // Escape leaves it as it was.
    events.extend(press(55, Key::Escape));
    let mut counts = Vec::new();
    project.open(90, events, |project, frame, editor| {
        if [39, 54, 89].contains(&frame) {
            counts.push(red(&picture(editor)));
            assert_eq!(project.map(), text, "{frame}");
        }
        assert_eq!(editor.refused(), None, "{frame}");
    });
    assert!(counts[1] > counts[0] + 5000, "{counts:?}");
    assert_eq!(counts[2], counts[0]);
}

#[test]
fn a_light_goes_along_with_a_door_that_the_slider_moves() {
    let door = "box min -3 2.5 0  max -2 2.7 2  texture metal  entity slab\n\
        entity door  name slab  move \"5 0 0\"\n";
    let glow = GLOW.replace("0 1.5 1.5", "-2.5 2 1.5") + door;
    let glow = glow.replace("name glow", "name glow  carrier slab  radius 2");
    let text = format!("{DARK}{glow}");
    let mut project = Project::with_map("glow-ride", &text);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(12, on("door slab")));
    let mut slide = left(40, beside("Ride", 40.0));
    let release = slide.pop().unwrap().1;
    let [x, y] = beside("Ride", 120.0);
    slide.extend([(43, Event::PointerMoved { x, y }), (60, release)]);
    events.extend(slide);
    // The middle of what is red, from left to right.
    let middle = |image: &Image| {
        let [left, top, right, bottom] = IN_3D;
        let pixels = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
        let is_red = |(x, y): &(usize, usize)| {
            let i = (y * 1280 + x) * 4;
            image.rgba[i] > 60 && image.rgba[i] / 2 > image.rgba[i + 1]
        };
        let found: Vec<_> = pixels.filter(is_red).map(|(x, _)| x).collect();
        assert!(found.len() > 500, "{}", found.len());
        found.iter().sum::<usize>() / found.len()
    };
    let mut middles = Vec::new();
    project.open(80, events, |_, frame, editor| {
        if [39, 58, 79].contains(&frame) {
            middles.push(middle(&picture(editor)));
        }
    });
    assert!(middles[1] > middles[0] + 50, "{middles:?}");
    assert_eq!(middles[2], middles[0]);
}
