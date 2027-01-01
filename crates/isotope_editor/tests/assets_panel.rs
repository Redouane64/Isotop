// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel Assets with the files of a real project: people look at a model that is too
//! heavy, save a lighter copy of it, and put it into the map.

mod editor;

use editor::*;
use platform_api::Event;
use render_api::Image;
use std::fs;
use std::path::PathBuf;

const FLOOR: &str = "isotope-map 1
spawn at -3 0 0  facing 0
box min -4 -3 -0.5  max 4 3 0  texture concrete
";
const IN_3D: [f32; 2] = [760.0, 520.0];

/// A project with a drum that is over its limits, and the folder of its models.
fn project(test: &str) -> (Project, PathBuf) {
    let project = Project::with_map(test, FLOOR);
    let game = project.workspace.join("game");
    let settings = fs::read_to_string(game.join("isotope.toml")).unwrap();
    let settings = format!("{settings}\n[models.small_prop]\ntriangles = 60\n");
    fs::write(game.join("isotope.toml"), settings).unwrap();
    for folder in ["models", "sounds"] {
        fs::create_dir_all(game.join(folder)).unwrap();
    }
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(game.join("models/drum.glb"), drum).unwrap();
    let sound = include_bytes!("../../../test-files/sounds/button.wav");
    fs::write(game.join("sounds/button.wav"), sound).unwrap();
    (project, game.join("models"))
}

/// Opens the panel with the models at frame 3.
fn models(mut events: Vec<(u32, Event)>) -> Vec<(u32, Event)> {
    let mut all = menu(3, "View", "Assets");
    all.extend(left(15, on("Models")));
    all.append(&mut events);
    all
}

fn keep(image: &Image, name: &str) {
    if let Ok(folder) = std::env::var("PICTURES") {
        save(image, &format!("{folder}/{name}.png"));
    }
}

#[test]
fn a_heavy_model_gets_a_lighter_copy_with_a_click() {
    let (mut project, folder) = project("assets-lighter");
    let mut events = models(left(25, on("drum")));
    // The button is below its pictures.
    let down = Event::Scrolled {
        dx: 0.0,
        dy: -300.0,
    };
    events.push((45, down));
    events.extend(left(50, on("Save a lighter copy")));
    events.extend(left(75, on("Sounds")));
    project.open(100, events, |_, frame, editor| {
        if [24, 49, 74, 99].contains(&frame) {
            keep(&picture(editor), &format!("assets-{frame}"));
        }
        if frame == 49 {
            for text in ["As it is", "Lighter copy"] {
                editor.place_of(text).unwrap();
            }
        }
    });
    let copy = fs::read(folder.join("drum-light.glb")).unwrap();
    let whole = include_bytes!("../../../test-files/models/drum.glb");
    assert!(copy.starts_with(b"glTF") && copy != whole);
    assert_eq!(fs::read(folder.join("drum.glb")).unwrap(), whole);
}

#[test]
fn a_model_is_dragged_from_its_picture_into_the_map() {
    let (mut project, _) = project("assets-drag");
    let mut drag = left(25, on("drum"));
    let [x, y] = IN_3D;
    drag.insert(2, (28, Event::PointerMoved { x, y }));
    drag[3].0 = 40;
    project.open(50, models(drag), |_, frame, editor| {
        if frame == 39 {
            keep(&picture(editor), "assets-drag");
        }
    });
    let map = project.map();
    let line = map.lines().last().unwrap();
    assert!(line.starts_with("model drum  at "), "{map}");
}

#[test]
fn the_large_picture_follows_the_file() {
    let (mut project, folder) = project("assets-follows");
    let mut seen = Vec::new();
    let mut is_replaced = false;
    project.open(
        90,
        models(left(25, on("drum"))),
        |_, frame, editor| match frame {
            49 => seen.push(picture(editor)),
            50 if !is_replaced => {
                is_replaced = true;
                let plant = include_bytes!("../../../test-files/models/plant.glb");
                fs::write(folder.join("drum.glb"), plant).unwrap();
            }
            // The test does not wait as long as the clock of the window says.
            51..89 => std::thread::sleep(std::time::Duration::from_millis(50)),
            89 => {
                seen.push(picture(editor));
                // Below the picture is what the new file has.
                editor.place_of("Materials: pot, stem, flower").unwrap();
            }
            _ => {}
        },
    );
    keep(&seen[1], "assets-follows");
    assert!(seen[0].rgba != seen[1].rgba);
}
