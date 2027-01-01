// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The ribbon with the tools and what the chosen one offers, and the buttons beside the
//! menus.

mod editor;

use editor::*;
use isotope_editor::window::Editor;
use platform_api::Event;
use render_api::Image;

const TOOLS: [&str; 7] = ["Select", "Box", "Cut", "Corners", "Paint", "Place", "Model"];
/// Beside the menus, in their order.
const ACTS: [&str; 7] = [
    "Undo",
    "Redo",
    "Play here",
    "2D views",
    "Show marks",
    "Look at the change",
    "Let agents connect",
];
/// What the tool Select offers for a box, and in what order.
const FIRST_OPTION: &str = "Move";
const LAST_OPTION: &str = "Selected: box, line 5 (group)";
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
fn every_tool_can_be_reached_in_a_narrow_window() {
    for width in [1280, 900, 700, 500, 420, 250] {
        let mut project = Project::new(&format!("ribbon-{width}"));
        project.open(30, vec![resized(1, width)], |_, frame, editor| {
            if frame != 29 {
                return;
            }
            keep(editor, &format!("width-{width}"));
            // Whole groups go, the last ones first. The rest always fits.
            let missing = |texts: &[&'static str], from: f32, to: f32| {
                let mut last = from;
                let mut missing = None;
                for text in texts {
                    let Ok([x, y]) = editor.place_of(text) else {
                        missing.get_or_insert(*text);
                        continue;
                    };
                    assert_eq!(missing, None, "{text} at {width}");
                    assert!(x > last && x + 12.0 <= to, "{text} at {width}");
                    assert!(y < TOP);
                    last = x;
                }
                missing
            };
            let end = width as f32;
            let is_missing = missing(&TOOLS, 0.0, end).is_some();
            assert_eq!(is_missing, width < 420, "{width}");
            let more = editor.place_of("More").ok();
            assert_eq!(more.is_some(), is_missing, "{width}");
            assert!(more.is_none_or(|[x, _]| x + 16.0 <= end));
            // Their menus have them too.
            let help = editor.place_of("Help").unwrap()[0];
            let is_missing = missing(&ACTS, help, end).is_some();
            assert_eq!(is_missing, width < 500, "{width}");
        });
    }
}

#[test]
fn tools_without_a_place_are_in_a_menu() {
    let mut project = Project::new("ribbon-more");
    let mut events = vec![resized(1, 250)];
    events.extend(menu(10, "More", "Place"));
    project.open(30, events, |_, frame, editor| {
        if [9, 14, 29].contains(&frame) {
            keep(editor, &format!("more-{frame}"));
        }
        match frame {
            // The menu has all that is missing.
            14 => drop(editor.place_of("Model").unwrap()),
            // What the tool places.
            29 => assert!(editor.place_of("light").is_ok()),
            _ => {}
        }
    });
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
    events.push((
        30,
        Event::PointerMoved {
            x: 400.0,
            y: OPTIONS,
        },
    ));
    let wheel = |dy| Event::Scrolled { dx: 0.0, dy };
    events.extend((31..40).map(|at| (at, wheel(-200.0))));
    let mut places = Vec::new();
    project.open(60, events, |_, frame, editor| match frame {
        29 => {
            keep(editor, "options-29");
            assert!(x(editor, FIRST_OPTION) > 0.0);
            assert!(x(editor, LAST_OPTION) > 500.0);
            places.push(["Maps", "Box"].map(|text| editor.place_of(text).unwrap()));
        }
        59 => {
            keep(editor, "options-59");
            assert!(x(editor, FIRST_OPTION) < x(editor, "Model"));
            let last = x(editor, LAST_OPTION);
            assert!((0.0..500.0).contains(&last), "{last}");
            places.push(["Maps", "Box"].map(|text| editor.place_of(text).unwrap()));
        }
        _ => {}
    });
    // The tools stay where they are.
    assert_eq!(places[0], places[1]);
}

#[test]
fn what_is_selected_turns_by_the_chosen_step() {
    let text = "isotope-map 1\nambient 90 90 90\nspawn at 0 0 0\n\
        box min -4 -3 -0.5  max 8 8 0  texture tiles\n\
        box min 3 -1 0  max 4 1 3  texture tiles\n\
        cylinder min 6 6 0  max 7 7 3  texture tiles\n";
    let mut project = Project::with_map("ribbon-turn", text);
    let mut events = left(5, on("Select"));
    events.extend(left(10, [700.0, 360.0]));
    events.extend(left(20, on("Left 15°")));
    events.extend(left(35, on("Turn by 15°")));
    events.extend(left(40, on("45°")));
    events.extend(left(50, on("Right 45°")));
    events.extend(left(65, on("Turn by 45°")));
    events.extend(left(70, on("5°")));
    let mut maps = Vec::new();
    project.open(75, events, |project, frame, editor| {
        if [19, 34, 64].contains(&frame) {
            keep(editor, &format!("turn-{frame}"));
            maps.push(project.map());
        }
        if frame == 74 {
            editor.place_of("Left 5°").unwrap();
        }
    });
    let turned = |turn: &str| {
        text.replace(
            "max 4 1 3  texture tiles",
            &format!("max 4 1 3  texture tiles  turn {turn}"),
        )
    };
    assert_eq!(maps, [text.to_owned(), turned("15"), turned("-30")]);
}
