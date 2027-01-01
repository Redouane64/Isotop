// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! People drag a model from a panel into a view of the map. The panel is only in this test.

mod editor;

use editor::*;
use editor_api::{ChosenModel, Dragged, Open, Panel, Panels, Request, egui};
use modules::{Module, RegisterError, Registry};
use platform_api::{Event, Key};
use render_api::Image;
use std::fs;

const FLOOR: &str = "isotope-map 1
spawn at -3 0 0  facing 0
box min -4 -3 -0.5  max 4 3 0  texture concrete
";
/// On the floor in the 3D view, and in the view from above. The panel is right of both.
const IN_3D: [f32; 2] = [640.0, 520.0];
const ABOVE: [f32; 2] = [860.0, 250.0];

struct ShelfModule;

impl Module for ShelfModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "sample_shelf",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Panels>().0.push(Box::new(Shelf));
        Ok(())
    }
}

/// Has labels that people can drag.
struct Shelf;

impl Panel for Shelf {
    fn name(&self) -> &str {
        "Shelf"
    }

    fn draw(&mut self, ui: &mut egui::Ui, _: &Open, _: &mut Vec<Request>) {
        for model in ["drum", "broken"] {
            let label = egui::Label::new(format!("A {model}")).selectable(false);
            let label = ui.add(label.sense(egui::Sense::drag()));
            label.dnd_set_drag_payload(Dragged::Model(model.into()));
        }
    }
}

/// Opens the panel, plays the events from frame 20 on, and returns the map and a picture
/// of each of these frames. `chosen` is the model that people chose before.
fn play(
    test: &str,
    chosen: &str,
    mut events: Vec<(u32, Event)>,
    frames: &[u32],
) -> Vec<(String, Image)> {
    let mut project = Project::with_map(test, FLOOR);
    let folder = project.workspace.join("game/models");
    fs::create_dir_all(&folder).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(folder.join("drum.glb"), drum).unwrap();
    fs::write(folder.join("broken.glb"), "no model").unwrap();
    let list = [isotope_editor::MODULES, &[&ShelfModule as &dyn Module]].concat();
    let mut registry = modules::assemble(&list).unwrap();
    registry.slot::<ChosenModel>().set(chosen);
    events.extend(menu(3, "View", "Shelf"));
    events.sort_by_key(|(frame, _)| *frame);
    let mut seen = Vec::new();
    let end = frames.last().unwrap() + 1;
    project.open_in(
        registry,
        Some("game"),
        end,
        events,
        |project, frame, editor| {
            if frames.contains(&frame) {
                let image = picture(editor);
                if let Ok(folder) = std::env::var("PICTURES") {
                    save(&image, &format!("{folder}/{test}-{frame}.png"));
                }
                seen.push((project.map(), image));
            }
        },
    );
    seen
}

fn moved([x, y]: [f32; 2]) -> Event {
    Event::PointerMoved { x, y }
}

/// Holds it over a place from frame `at` + 3 to `at` + 15, so that its file can be read.
fn carry(at: u32, what: &'static str, to: [f32; 2]) -> Vec<(u32, Event)> {
    let mut events = left(at, on(what));
    events.insert(2, (at + 3, moved(to)));
    events[3].0 = at + 15;
    events
}

fn models(map: &str) -> Vec<&str> {
    let lines = map.lines();
    lines.filter(|line| line.starts_with("model ")).collect()
}

/// It gets the line that a click with the tool adds at the same place.
fn assert_dropped_as_clicked(test: &str, at: [f32; 2], start: Vec<(u32, Event)>) {
    let mut events = start.clone();
    events.extend(carry(30, "A drum", at));
    let dragged = play(&format!("{test}-dragged"), "", events, &[29, 44, 60]);
    let mut events = start;
    events.extend(left(25, on("Model")));
    events.extend(left(40, at));
    let clicked = play(&format!("{test}-clicked"), "drum", events, &[60]);
    let line = models(&clicked[0].0);
    assert_eq!(line.len(), 1, "{line:?}");
    assert_eq!(models(&dragged[2].0), line);
    // Before that, it only shows where the model would go.
    assert_eq!(dragged[1].0, FLOOR);
    assert!(difference(&dragged[0].1, &dragged[1].1) > 50);
}

#[test]
fn a_model_goes_where_people_let_go_of_it_in_the_3d_view() {
    assert_dropped_as_clicked("drop-3d", IN_3D, Vec::new());
}

#[test]
fn a_model_goes_where_people_let_go_of_it_in_a_2d_view() {
    assert_dropped_as_clicked("drop-2d", ABOVE, menu(15, "View", "2D views"));
}

#[test]
fn nothing_is_placed_or_left_behind_if_people_change_their_mind() {
    for name in ["escape", "away", "back"] {
        let mut events = carry(25, "A drum", IN_3D);
        match name {
            "escape" => events.extend(press(39, Key::Escape)),
            // Another window gets the release.
            "away" => *events.last_mut().unwrap() = (39, Event::FocusLost),
            // Below the labels in the panel, before the release.
            _ => events.insert(3, (39, moved([1150.0, 500.0]))),
        }
        // Neither do later clicks place it.
        events.extend(left(50, [640.0, 500.0]));
        events.extend(left(55, [640.0, 500.0]));
        let seen = play(&format!("drop-{name}"), "", events, &[24, 38, 49, 65]);
        let [before, over, after, end] = &seen[..] else {
            panic!("{} pictures", seen.len());
        };
        assert!(difference(&before.1, &over.1) > 50, "{name}");
        assert_eq!(difference(&before.1, &after.1), 0, "{name}");
        assert_eq!(end.0, FLOOR, "{name}");
    }
}

#[test]
fn the_chosen_tool_waits_for_the_end_of_the_drag() {
    let mut events = left(20, on("Box"));
    events.extend(carry(30, "A drum", IN_3D));
    events.extend(drag(60, [400.0, 500.0], [500.0, 600.0]));
    let seen = play("drop-box", "", events, &[59, 80]);
    let [dropped, end] = &seen[..] else {
        panic!("{} pictures", seen.len());
    };
    let boxes = |map: &str| map.lines().filter(|line| line.starts_with("box ")).count();
    assert_eq!((models(&dropped.0).len(), boxes(&dropped.0)), (1, 1));
    assert_eq!((models(&end.0).len(), boxes(&end.0)), (1, 2), "{}", end.0);
}

#[test]
fn the_window_says_why_a_model_cannot_be_placed() {
    let mut project = Project::with_map("drop-why", FLOOR);
    let folder = project.workspace.join("game/models");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("broken.glb"), "no model").unwrap();
    let mut events = menu(3, "View", "Shelf");
    events.extend(left(20, on("Box")));
    events.extend(carry(30, "A broken", IN_3D));
    let mut said = Vec::new();
    project.open_adding(
        &[&ShelfModule],
        Some("game"),
        60,
        events,
        |_, frame, editor| {
            if [29, 44, 59].contains(&frame) {
                // It lists every text that it does not find.
                said.push(editor.place_of("nothing like this").unwrap_err());
            }
        },
    );
    let has = |i: usize, text: &str| said[i].contains(text);
    assert!(!has(0, "broken can't be shown"));
    assert!(has(1, "broken can't be shown") && !has(1, "Nothing was placed"));
    assert!(
        has(2, "Nothing was placed. broken can't be shown"),
        "{}",
        said[2]
    );
    assert_eq!(project.map(), FLOOR);
}
