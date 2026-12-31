// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Chooses materials by their pictures, in the bar of a tool.

mod editor;

use editor::*;
use platform_api::{Event, MouseButton};
use render_api::Image;
use std::fs;
use std::time::Duration;

const PINK: [u8; 3] = [255, 0, 255];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// The button that shows what is chosen, behind the sizes of the grid.
const CHOSEN: [f32; 2] = [496.0, OPTIONS];
/// The first picture of its list, as far from the button as the list places it.
const FIRST: [f32; 2] = [CHOSEN[0] - 8.0, CHOSEN[1] + 77.0];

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
    events.extend(left(20, CHOSEN));
    events.extend(typed(30, "nowhere"));
    project.open(40, events, |_, frame, editor| {
        if frame == 39 {
            let button = editor.place_of("Use the name \"nowhere\" anyway").unwrap();
            assert!(button[1] < height as f32 - 10.0, "{button:?}");
        }
    });
}
