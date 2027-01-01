// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel with the list of entities.

mod editor;

use editor::*;
use platform_api::{Event, Key};
use render_api::Image;
use std::cell::RefCell;

/// The buttons beside the search, by what screen readers call them.
const BY_LINKS: &str = "By links";
const LOOK: &str = "Look at what is selected";

/// Opens the map, and notes before some frames which of the texts can be seen.
fn see(
    project: &mut Project,
    events: Vec<(u32, Event)>,
    frames: &[u32],
    texts: &[&str],
) -> (Vec<Vec<bool>>, Vec<Image>) {
    let (mut found, mut pictures) = (Vec::new(), Vec::new());
    let last = frames.last().unwrap() + 1;
    project.open(last, events, |_, frame, editor| {
        if frames.contains(&frame) {
            let is_there = texts.iter().map(|text| editor.place_of(text).is_ok());
            found.push(is_there.collect());
            pictures.push(picture(editor));
        }
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        let name = std::thread::current().name().unwrap().to_owned();
        for (image, frame) in pictures.iter().zip(frames) {
            save(image, &format!("{folder}/{name}-{frame}.png"));
        }
    }
    (found, pictures)
}

#[test]
fn a_closed_section_stays_closed_until_something_in_it_is_selected() {
    let mut project = Project::new("sections");
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("door (1)")));
    events.extend(left(30, above_map([1.5, 6.1])));
    let seen = RefCell::new(Vec::new());
    project.open(40, events, |project, frame, editor| {
        if frame == 15 {
            project.write_map(&project.map().replace("entity door", "\nentity door"));
        }
        if [9, 14, 29, 39].contains(&frame) {
            seen.borrow_mut().push(editor.place_of("door hall").is_ok());
        }
    });
    assert_eq!(seen.into_inner(), [true, false, false, true]);
}

#[test]
fn a_search_opens_what_it_finds() {
    let mut project = Project::new("search");
    project.add("entity stop  name far");
    let mut events = left(5, on("door (1)"));
    events.extend(write(15, on("Search entities"), "hall"));
    events.extend(press(30, Key::Escape));
    let texts = ["door hall", "stop far"];
    let (found, _) = see(&mut project, events, &[4, 14, 29, 40], &texts);
    let expected = [[true, true], [false, true], [true, false], [false, true]];
    assert_eq!(found, expected);
}

#[test]
fn only_the_button_the_key_and_a_double_click_move_the_camera() {
    let mut project = Project::new("focus");
    project.add("entity stop  name far");
    let twice = |at: u32, text| {
        let mut events = left(at, on(text));
        let again = left(at, on(text)).split_off(1);
        events.extend(again.into_iter().map(|(at, event)| (at + 2, event)));
        events
    };
    let mut events = left(5, on("door hall"));
    events.extend(left(12, on(LOOK)));
    // The list is too low for all of it.
    events.extend(left(16, on("stop (1)")));
    events.extend(left(20, on("light 1")));
    events.extend(press(28, Key::Letter('F')));
    events.extend(twice(35, "door hall"));
    // It has no place, so nothing happens.
    events.extend(left(42, on("stop (1)")));
    events.extend(left(46, on("stop far")));
    events.extend(left(50, on(LOOK)));
    events.extend(press(55, Key::Letter('F')));
    // Only a letter of the search.
    events.extend(left(60, on("door hall")));
    events.extend(left(65, on("Search entities")));
    events.push((70, key(Key::Letter('F'), true)));
    events.push((70, Event::Typed('f')));
    let frames = [4, 11, 19, 27, 34, 44, 58, 72];
    let (_, pictures) = see(&mut project, events, &frames, &[]);
    let moved = pictures
        .windows(2)
        .map(|pair| difference(&pair[0], &pair[1]));
    let moved: Vec<_> = moved.map(|count| count > 5000).collect();
    assert_eq!(moved, [false, true, false, true, true, false, false]);
}

#[test]
fn a_shape_of_an_entity_is_selected_alone() {
    let mut project = Project::new("shape-row");
    project.add("box min 7 0 0  max 7.5 1 2  texture metal  entity hall");
    let mut events = left(5, on("Inside of door hall"));
    events.extend(left(12, on("box, line 9")));
    events.extend(press(20, Key::Letter('F')));
    events.extend(left(30, on("door hall")));
    events.extend(press(38, Key::Letter('F')));
    let texts = ["box, line 8", "box, line 9"];
    let (found, pictures) = see(&mut project, events, &[4, 11, 29, 45], &texts);
    assert_eq!(found[..2], [[false, false], [true, true]]);
    assert!(difference(&pictures[2], &pictures[3]) > 5000);
}

#[test]
fn a_light_chosen_in_the_list_counts_although_a_tool_has_something_else() {
    const RED: [u8; 3] = [255, 0, 0];
    let mut project = Project::new("list-and-tool");
    project.add("light at 6 6 2  color 255 0 0  radius 2");
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(20, above_map([1.5, 6.1])));
    events.extend(left(30, on("light 2")));
    // A click in a view counts again.
    events.extend(left(40, above_map([1.5, 6.1])));
    let (_, pictures) = see(&mut project, events, &[29, 39, 49], &[]);
    let in_panel = |image: &Image| {
        let [left, top, right, bottom] = PROPERTIES;
        let pixels = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
        let is_red = |(x, y): &(usize, usize)| image.rgba[(y * 1280 + x) * 4..][..3] == RED;
        pixels.filter(is_red).count()
    };
    let shown: Vec<_> = pictures.iter().map(|image| in_panel(image) > 100).collect();
    assert_eq!(shown, [false, true, false]);
}

#[test]
fn links_are_shown_as_a_tree() {
    let mut project = Project::new("tree");
    project.add("entity relay  name one  target \"hall two\"");
    project.add("entity relay  name two  target one");
    let mut events = left(5, on(BY_LINKS));
    events.extend(left(12, on("Inside of relay one")));
    let texts = ["relay one", "relay two", "door hall", "door (1)"];
    let (found, _) = see(&mut project, events, &[4, 11, 20], &texts);
    assert_eq!(found[0], [true, true, true, true]);
    // The first is there again at the end of its circle, so it is no longer alone.
    assert_eq!(found[1], [false, true, true, false]);
    assert_eq!(found[2], [true, false, false, false]);
}

#[test]
fn thousands_of_entities_are_drawn_only_where_they_can_be_seen() {
    let mut text = MAP.to_owned();
    for i in 0..6000 {
        text += &format!("entity stop  name s{i}\n");
    }
    text += "entity stop  name last  next nobody\n";
    let mut project = Project::with_map("many", &text);
    let problem = "stop last: \"next\" refers to \"nobody\", which does not exist";
    let mut events = left(3, on("Problems: 1"));
    events.extend(left(10, on(problem)));
    let texts = ["door hall", "stop last"];
    let (found, _) = see(&mut project, events, &[9, 20], &texts);
    assert_eq!(found, [[true, false], [false, true]]);
}
