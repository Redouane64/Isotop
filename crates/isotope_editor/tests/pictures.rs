// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Chooses materials by their pictures, in the bar of a tool.

mod editor;

use editor::*;
use editor_api::{ModelView, Open, Panel, Panels, Request, egui};
use modules::{Info, Module, RegisterError, Registry};
use platform_api::{App, Event, MouseButton};
use render_api::Image;
use std::fs;
use std::time::Duration;

const PINK: [u8; 3] = [255, 0, 255];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// The button that shows what is chosen, behind the shapes of the tool Box.
const CHOSEN: [f32; 2] = [696.0, 52.0];
/// The first picture of its list, as far from the button as the list places it.
const FIRST: [f32; 2] = [CHOSEN[0] - 52.0, CHOSEN[1] + 78.0];

fn write_picture(project: &Project, name: &str, [r, g, b]: [u8; 3]) {
    let (width, height) = (200, 100);
    let rgba = [r, g, b, 255].repeat(width as usize * height as usize);
    let image = Image {
        width,
        height,
        rgba,
    };
    let file = project.workspace.join("game/textures").join(name);
    save(&image, file.to_str().unwrap());
}

/// How many pixels have a color, below the bars or in them.
fn count(image: &Image, is_below: bool, color: [u8; 3]) -> usize {
    let rows = image.rgba.chunks(image.width as usize * 4).enumerate();
    let rows = rows.filter(|(y, _)| (*y >= TOP as usize) == is_below);
    let pixels = rows.flat_map(|(_, row)| row.chunks(4));
    pixels.filter(|pixel| pixel[..3] == color).count()
}

fn typed(at: u32, text: &str) -> Vec<(u32, Event)> {
    text.chars().map(|c| (at, Event::Typed(c))).collect()
}

fn keep(pictures: &[Image], name: &str) {
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, picture) in pictures.iter().enumerate() {
            save(picture, &format!("{folder}/{name}-{i}.png"));
        }
    }
}

#[test]
fn a_box_gets_a_texture_that_is_chosen_by_its_picture() {
    let mut project = Project::new("chooser");
    for i in 0..256 {
        write_picture(&project, &format!("many-{i}.png"), GREEN);
    }
    write_picture(&project, "zebra.png", PINK);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Box")));
    events.extend(left(20, CHOSEN));
    events.extend(typed(35, "ZEB"));
    let [x, y] = FIRST;
    events.push((45, Event::PointerMoved { x, y }));
    events.extend(left(60, FIRST));
    events.extend(drag(80, MIDDLE, [MIDDLE[0] + 150.0, MIDDLE[1] + 100.0]));
    let mut pictures = Vec::new();
    project.open(100, events, |project, frame, editor| {
        if [19, 34, 44, 59, 70].contains(&frame) {
            pictures.push(picture(editor));
        }
        match frame {
            71 => write_picture(project, "zebra.png", BLUE),
            // The clock of this window is faster than that of the files.
            72..79 if count(&picture(editor), false, BLUE) == 0 => {
                std::thread::sleep(Duration::from_millis(300));
            }
            79 => pictures.push(picture(editor)),
            _ => {}
        }
    });
    keep(&pictures, "chooser");
    let below = |i: usize, color| count(&pictures[i], true, color);
    let above = |i: usize, color| count(&pictures[i], false, color);
    // Each is 64 pixels wide and half as high.
    let one = 64 * 32;
    assert_eq!(below(0, GREEN), 0);
    assert!(below(1, GREEN) > 10 * one);
    assert_eq!((below(2, GREEN), below(2, PINK)), (0, one));
    // The preview is 256 pixels wide.
    let pink = below(3, PINK);
    assert!(pink >= 256 * 128, "{pink}");
    assert_eq!(below(4, PINK), 0, "the list is still open");
    assert!(above(4, PINK) > 50 && above(4, BLUE) == 0);
    assert!(above(5, PINK) == 0 && above(5, BLUE) > 50);
    let map = project.map();
    let new = map.lines().find(|line| line.contains("texture zebra"));
    assert!(new.is_some_and(|line| line.starts_with("box min")), "{map}");
}

#[test]
fn a_broken_texture_is_marked() {
    let mut project = Project::new("broken");
    let textures = project.workspace.join("game/textures");
    fs::write(textures.join("aa-bad.png"), "not a picture").unwrap();
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Box")));
    events.extend(left(20, CHOSEN));
    events.extend(typed(30, "aa-"));
    let [x, y] = FIRST;
    events.push((40, Event::PointerMoved { x, y }));
    events.extend(click(55, x, y, MouseButton::Left));
    events.push((60, Event::PointerMoved { x: 640.0, y: 500.0 }));
    let mut pictures = Vec::new();
    project.open(80, events, |project, frame, editor| {
        if [19, 39, 54, 70].contains(&frame) {
            pictures.push(picture(editor));
        }
        match frame {
            71 => write_picture(project, "aa-bad.png", GREEN),
            72..79 if count(&picture(editor), false, GREEN) == 0 => {
                std::thread::sleep(Duration::from_millis(300));
            }
            79 => pictures.push(picture(editor)),
            _ => {}
        }
    });
    keep(&pictures, "broken");
    let error = ui_egui::egui::Visuals::dark().error_fg_color;
    let error = [error.r(), error.g(), error.b()];
    let marked = |i: usize| [true, false].map(|is_below| count(&pictures[i], is_below, error));
    assert_eq!(marked(0), [0, 0]);
    // The frame around its picture is 2 pixels thick.
    assert!(marked(1)[0] >= 4 * 62 * 2, "{:?}", marked(1));
    assert!(
        marked(2)[0] > marked(1)[0],
        "the preview says what is wrong"
    );
    assert_eq!(marked(3)[0], 0);
    assert!(marked(3)[1] > 10, "the button is not marked");
    assert_eq!(marked(4), [0, 0], "it is still marked after a repair");
}

#[test]
fn the_list_fits_into_a_small_window() {
    let mut project = Project::new("small-list");
    let (width, height) = (640, 360);
    let mut events = vec![(1, Event::Resized { width, height })];
    events.extend(left(10, on("Box")));
    events.extend(left(20, on("concrete")));
    events.extend(typed(30, "nowhere"));
    project.open(40, events, |_, frame, editor| {
        if frame == 39 {
            let button = editor.place_of("Use the name \"nowhere\" anyway").unwrap();
            assert!(button[1] < height as f32 - 10.0, "{button:?}");
        }
    });
}

#[test]
fn a_model_gets_another_one_that_is_chosen_by_its_picture() {
    let mut project = Project::new("model-chooser");
    let models = project.workspace.join("game/models");
    fs::create_dir_all(models.join("garden")).unwrap();
    for (name, bytes) in [
        ("drum", DRUM),
        ("garden/plant", PLANT),
        ("aa-bad", &b"no model"[..]),
    ] {
        fs::write(models.join(format!("{name}.glb")), bytes).unwrap();
    }
    project.add("model drum at 1.5 6 0  entity hall");
    let mut events = left(5, on("Inside of door hall"));
    events.extend(left(12, on("model drum, line 9")));
    // So that the others come into view.
    events.extend(left(20, on("Place rows")));
    events.extend(left(26, on("Shape rows")));
    events.extend(left(35, on("model: value")));
    events.push((50, on_plant()));
    events.extend(click_there(70));
    let mut pictures = Vec::new();
    let mut texts = Vec::new();
    project.open(90, events, |_, frame, editor| {
        if [34, 49, 69, 89].contains(&frame) {
            pictures.push(picture(editor));
            let has = |text: &str| editor.place_of(text).is_ok();
            texts.push([has("aa-bad"), has("models/garden/plant.glb")]);
        }
    });
    keep(&pictures, "model");
    assert_eq!(texts, [[false; 2], [true, false], [true; 2], [false; 2]]);
    // What is behind each model.
    let behind = |i: usize| count(&pictures[i], true, [61, 69, 79]);
    // Two pictures in the list, of which the models hide some, and a large one.
    assert!((3000..2 * 64 * 64).contains(&behind(1)), "{}", behind(1));
    assert!(behind(2) > behind(1) + 20_000, "{}", behind(2));
    let map = project.map();
    assert!(
        map.contains("model garden/plant at 1.5 6 0  entity hall"),
        "{map}"
    );
}

const DRUM: &[u8] = include_bytes!("../../../test-files/models/drum.glb");
const PLANT: &[u8] = include_bytes!("../../../test-files/models/plant.glb");

fn on_plant() -> Event {
    let [x, y] = on("garden/plant");
    Event::PointerMoved { x, y }
}

/// Where the pointer is.
fn click_there(at: u32) -> Vec<(u32, Event)> {
    let button = MouseButton::Left;
    let press = |pressed| Event::MouseButton { button, pressed };
    vec![(at, press(true)), (at + 1, press(false))]
}

/// Shows a model that walks.
struct Walker;

impl Module for Walker {
    fn info(&self) -> Info {
        Info {
            name: "walker",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Panels>().0.push(Box::new(Self));
        Ok(())
    }
}

impl Panel for Walker {
    fn name(&self) -> &str {
        "Walker"
    }

    fn draw(&mut self, ui: &mut egui::Ui, open: &Open, _: &mut Vec<Request>) {
        let view = ModelView {
            model: "player".into(),
            facing: 0.0,
            pitch: 0.0,
            zoom: 1.0,
            animation: Some("walk".into()),
            has_hitboxes: false,
            is_lighter: false,
            size: [150, 150],
        };
        if let Some(picture) = open.library.model_view(&view) {
            ui.image(picture);
        }
    }
}

#[test]
fn a_model_moves_in_a_panel() {
    let mut project = Project::new("walker");
    let models = project.workspace.join("game/models");
    fs::create_dir_all(&models).unwrap();
    let player = include_bytes!("../../../test-files/models/player.glb");
    fs::write(models.join("player.glb"), player).unwrap();
    let events = menu(2, "View", "Walker");
    let (mut pictures, mut rests) = (Vec::new(), Vec::new());
    project.open_adding(&[&Walker], Some("game"), 30, events, |_, frame, editor| {
        if frame >= 20 {
            std::thread::sleep(Duration::from_millis(100));
            pictures.push(picture(editor));
            let rest = editor.rest(Duration::from_millis(100) * frame).unwrap();
            rests.push(rest);
        }
    });
    keep(&pictures, "walker");
    let changes = pictures.windows(2).filter(|two| two[0].rgba != two[1].rgba);
    assert!(changes.count() >= 5);
    let soon = Duration::from_millis(20);
    assert!(rests.iter().all(|rest| *rest <= soon), "{rests:?}");
}
