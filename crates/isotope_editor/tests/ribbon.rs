// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The tool bar with icons, and the row below it with what the chosen tool offers.

mod editor;

use editor::*;
use isotope_editor::window::Editor;
use platform_api::Event;
use render_api::Image;

const TOOLS: [&str; 7] = ["Select", "Box", "Cut", "Corners", "Paint", "Place", "Model"];
/// The rest, in their order.
const ACTS: [&str; 7] = [
    "Undo",
    "Redo",
    "2D views",
    "Show marks",
    "Look at the change",
    "Play here",
    "Let agents connect",
];
/// What the tool Select offers for a box, and in what order.
const FIRST_OPTION: &str = "0.05 m";
const LAST_OPTION: &str = "Line 5";
/// Behind the tool that is chosen.
const CHOSEN: [u8; 3] = [0, 92, 128];

fn resized(at: u32, width: u32) -> (u32, Event) {
    (at, Event::Resized { width, height: 720 })
}

fn keep(editor: &mut Editor, name: &str) {
    if let Ok(folder) = std::env::var("PICTURES") {
        save(&picture(editor), &format!("{folder}/ribbon-{name}.png"));
    }
}

fn x(editor: &Editor, text: &str) -> f32 {
    editor.place_of(text).unwrap()[0]
}

/// Whether this pixel is as behind a chosen tool.
fn is_chosen(image: &Image, [x, y]: [f32; 2]) -> bool {
    let i = (y as usize * image.width as usize + x as usize) * 4;
    image.rgba[i..i + 3] == CHOSEN
}

#[test]
fn choosing_a_tool_marks_it_and_moves_nothing() {
    let mut project = Project::new("ribbon-choose");
    let clicks = TOOLS.iter().zip((10..).step_by(10));
    let mut events: Vec<_> = clicks.flat_map(|(tool, at)| left(at, on(tool))).collect();
    // The same again puts it away.
    events.extend(left(80, on("Model")));
    // Away from what lights up under the pointer.
    let away = Event::PointerMoved { x: 700.0, y: 700.0 };
    events.extend((14..90).step_by(10).map(|at| (at, away)));
    let places = |editor: &Editor| {
        let texts = TOOLS.iter().chain(&ACTS).chain(&["Maps", "Properties"]);
        texts
            .map(|text| editor.place_of(text).unwrap())
            .collect::<Vec<_>>()
    };
    let mut before = None;
    project.open(90, events, |_, frame, editor| {
        if frame % 10 != 9 {
            return;
        }
        keep(editor, &format!("choose-{frame}"));
        let now = places(editor);
        let image = picture(editor);
        // In a corner of each button, beside its icon.
        let chosen = |i: &usize| is_chosen(&image, [now[*i][0] - 18.0, now[*i][1]]);
        let chosen: Vec<_> = (0..TOOLS.len() + ACTS.len()).filter(chosen).collect();
        let expected = match frame / 10 {
            0 | 8 => vec![],
            i => vec![i as usize - 1],
        };
        assert_eq!(chosen, expected, "{frame}");
        let is_empty = editor.place_of("Choose a tool to see here what it offers.");
        assert_eq!(is_empty.is_ok(), expected.is_empty(), "{frame}");
        assert_eq!(&now, before.get_or_insert(now.clone()), "{frame}");
    });
}

#[test]
fn every_button_can_be_reached_in_a_narrow_window() {
    for width in [1280, 900, 700, 500, 420, 250] {
        let mut project = Project::new(&format!("ribbon-{width}"));
        project.open(30, vec![resized(1, width)], |_, frame, editor| {
            if frame != 29 {
                return;
            }
            keep(editor, &format!("width-{width}"));
            let mut last = 0.0;
            let mut is_missing = false;
            for text in TOOLS.iter().chain(&ACTS) {
                let Ok([x, y]) = editor.place_of(text) else {
                    is_missing = true;
                    continue;
                };
                // Whole groups go, the last ones first.
                assert!(!is_missing, "{text} at {width}");
                assert!(x > last && x + 16.0 <= width as f32, "{text} at {width}");
                assert!(y < TOP);
                last = x;
            }
            let more = editor.place_of("More").ok();
            assert_eq!(more.is_some(), is_missing, "{width}");
            assert!(more.is_none_or(|[x, _]| x > last && x + 16.0 <= width as f32));
            assert_eq!(is_missing, width < 700, "{width}");
        });
    }
}

#[test]
fn buttons_without_a_place_are_in_a_menu() {
    let mut project = Project::new("ribbon-more");
    let mut events = vec![resized(1, 250)];
    events.extend(menu(10, "More", "2D views"));
    events.extend(menu(30, "More", "Place"));
    let mut seen = Vec::new();
    project.open(50, events, |_, frame, editor| {
        if [9, 14, 29, 34, 49].contains(&frame) {
            keep(editor, &format!("more-{frame}"));
            seen.push(picture(editor));
        }
        match frame {
            // The menu has all that is missing.
            14 => {
                for text in &ACTS[2..] {
                    editor.place_of(text).unwrap();
                }
            }
            // What the tool places.
            49 => assert!(editor.place_of("light").is_ok()),
            _ => {}
        }
    });
    assert!(seen[0].rgba != seen[2].rgba, "the 2D views");
}

#[test]
fn a_tooltip_names_a_button_without_a_text() {
    let mut project = Project::new("ribbon-tooltip");
    let why = "Nothing was taken back";
    let named = format!("Redo: {why}");
    let [x, y] = on("Redo");
    let events = vec![
        (5, Event::PointerMoved { x, y }),
        resized(20, 600),
        (24, Event::PointerMoved { x, y }),
    ];
    project.open(45, events, |_, frame, editor| {
        let has = |text: &str| editor.place_of(text).is_ok();
        match frame {
            19 => assert!(has(why) && !has(&named)),
            44 => assert!(has(&named) && !has(why)),
            _ => {}
        }
    });
}

#[test]
fn a_tooltip_names_the_keys_that_do_the_same() {
    let mut project = Project::new("ribbon-keys");
    let [x, y] = on("Play here");
    let events = vec![(5, Event::PointerMoved { x, y })];
    let hint = "Starts the game where the camera is, or else at a player start\nF5";
    project.open(20, events, |_, frame, editor| {
        if frame == 19 {
            editor.place_of(hint).unwrap();
        }
    });
}

#[test]
fn the_wheel_shows_the_rest_of_what_a_tool_offers() {
    let mut project = Project::with_map(
        "ribbon-options",
        "isotope-map 1\nambient 90 90 90\nspawn at 0 0 0\n\
         box min -4 -3 -0.5  max 4 3 0  texture tiles\n\
         box min 3 -1 0  max 4 1 3  texture tiles\n",
    );
    let mut events = vec![resized(1, 500)];
    events.extend(left(10, on("Select")));
    // On the box in front of the camera.
    events.extend(left(20, [250.0, 360.0]));
    let (x, y) = (250.0, OPTIONS);
    events.push((30, Event::PointerMoved { x, y }));
    let wheel = |dy| Event::Scrolled { dx: 0.0, dy };
    events.extend((31..40).map(|at| (at, wheel(-200.0))));
    let mut places = Vec::new();
    let mut between = 0.0;
    project.open(60, events, |_, frame, editor| match frame {
        29 => {
            keep(editor, "options-29");
            assert!(self::x(editor, FIRST_OPTION) > 0.0);
            assert!(self::x(editor, LAST_OPTION) > 500.0);
            places.push(editor.place_of("Maps").unwrap());
        }
        59 => {
            keep(editor, "options-59");
            assert!(self::x(editor, FIRST_OPTION) < 0.0);
            between = self::x(editor, "Turn left") - self::x(editor, "Hollow");
            let last = self::x(editor, LAST_OPTION);
            assert!((0.0..500.0).contains(&last), "{last}");
            places.push(editor.place_of("Maps").unwrap());
        }
        _ => {}
    });
    assert_eq!(places[0], places[1]);
    // The menu and the angle between them are as wide as in a large window.
    assert!(between > 200.0, "{between}");
}
