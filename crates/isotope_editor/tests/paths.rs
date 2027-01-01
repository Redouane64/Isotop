// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Paths are drawn, bent, named and deleted in the window.

mod editor;

use editor::*;
use platform_api::{Event, Key, MouseButton};
use render_api::Image;

const ROOM: &str = "isotope-map 1
ambient 90 90 90
spawn at -3.3 2.3 0
box min -4 -3 -0.5  max 4 3 0  texture tiles
";
const LINE: &str = "path line  at -3 -2 0.1  at 3 -2 0.1 radius 1  at 3 2 0.1
sweep line  min -0.1 0  max 0.1 0.1  texture metal
";
const PATH: [u8; 3] = [255, 120, 205];

fn play(
    project: &mut Project,
    frames: &[u32],
    events: Vec<(u32, Event)>,
    name: &str,
) -> (Vec<String>, Vec<Image>) {
    let (mut maps, mut pictures) = (Vec::new(), Vec::new());
    let last = *frames.last().unwrap();
    project.open(last + 1, events, |project, frame, editor| {
        if frames.contains(&frame) {
            maps.push(project.map());
            pictures.push(picture(editor));
            if let Ok(folder) = std::env::var("PICTURES") {
                let file = format!("{folder}/{name}-{frame}.png");
                save(pictures.last().unwrap(), &file);
            }
        }
        if frame == last {
            assert_eq!(editor.refused(), None);
        }
    });
    (maps, pictures)
}

fn pink(image: &Image, view: [usize; 4]) -> usize {
    count(image, view, PATH)
}

fn count(image: &Image, [left, top, right, bottom]: [usize; 4], color: [u8; 3]) -> usize {
    let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
    let is_it = |&(x, y): &(usize, usize)| {
        let i = (y * image.width as usize + x) * 4;
        (0..3).all(|c| image.rgba[i + c].abs_diff(color[c]) < 30)
    };
    places.filter(is_it).count()
}

#[test]
fn a_path_is_drawn_and_rails_are_laid_along_it() {
    let mut project = Project::with_map("path-draw", ROOM);
    let mut events = menu(3, "View", "2D views");
    events.extend(left(10, on("Path")));
    for (i, p) in [[-3.0, -2.0], [3.0, -2.0], [3.0, 2.0]]
        .into_iter()
        .enumerate()
    {
        events.extend(left(20 + i as u32 * 20, above(p, false)));
    }
    events.extend(press(80, Key::Enter));
    events.extend(left(100, on("Lay")));
    let (maps, _) = play(&mut project, &[79, 95, 125], events, "draw");
    assert_eq!(maps[0], ROOM);
    let line = maps[1].strip_prefix(ROOM).unwrap();
    assert_eq!(line, "path path-1  at -3 -2 0  at 3 -2 0  at 3 2 0\n");
    let rails = maps[2].strip_prefix(&*maps[1]).unwrap();
    assert_eq!(rails.matches("sweep path-1").count(), 2, "{rails}");
    assert_eq!(rails.matches("repeat path-1").count(), 1, "{rails}");
}

#[test]
fn all_views_show_the_curve_of_a_path_and_the_3d_view_can_hide_it() {
    let mut project = Project::with_map("path-views", &format!("{ROOM}{LINE}"));
    let mut events = menu(3, "View", "2D views");
    events.extend(menu(20, "View", "Invisible things"));
    events.extend(left(30, on("Paths")));
    events.extend(press(36, Key::Escape));
    events.extend(press(38, Key::Escape));
    let (_, pictures) = play(&mut project, &[18, 50], events, "views");
    for view in [IN_3D, ABOVE, FRONT, RIGHT] {
        assert!(pink(&pictures[0], view) > 20, "{view:?}");
    }
    // The 2D views always show everything.
    assert_eq!(pink(&pictures[1], IN_3D), 0);
    assert!(pink(&pictures[1], ABOVE) > 20);
    // The corner is round.
    let corner = above([3.0, -2.0], false).map(|n| n as usize);
    let near = [corner[0] - 4, corner[1] - 4, corner[0] + 4, corner[1] + 4];
    assert_eq!(pink(&pictures[0], near), 0);
}

#[test]
fn a_point_is_dragged_added_and_deleted_and_then_the_path_with_what_follows_it() {
    let mut project = Project::with_map("path-bend", &format!("{ROOM}{LINE}"));
    let mut events = menu(3, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(20, above([0.0, -2.0], false)));
    let (from, to) = ([-3.0, -2.0], [-3.0, -1.0]);
    events.extend(drag(40, above(from, false), above(to, false)));
    events.extend(press(70, Key::Delete));
    events.extend(press(90, Key::Escape));
    events.extend(press(95, Key::Delete));
    let (maps, _) = play(&mut project, &[35, 65, 85, 110], events, "bend");
    let line = |map: usize| maps[map].lines().nth(4).unwrap_or_default();
    assert_eq!(maps[0], format!("{ROOM}{LINE}"));
    assert_eq!(
        line(1),
        "path line  at -3 -1 0.1  at 3 -2 0.1 radius 1  at 3 2 0.1"
    );
    assert_eq!(line(2), "path line  at 3 -2 0.1 radius 1  at 3 2 0.1");
    assert_eq!(maps[3], ROOM);
}

#[test]
fn the_list_and_the_properties_show_a_path_and_rename_it_with_what_follows_it() {
    let mut project = Project::with_map("path-rows", &format!("{ROOM}{LINE}"));
    let mut events = left(10, on("path line"));
    events.extend(write(25, on("path: value"), "metro"));
    events.extend(press(33, Key::Enter));
    let (maps, _) = play(&mut project, &[20, 60], events, "rows");
    let renamed = LINE
        .replace("path line", "path metro")
        .replace("sweep line", "sweep metro");
    assert_eq!(maps[1], format!("{ROOM}{renamed}"));
}

/// A small train on a path through a wall, and a stop in the middle.
const TRAIN: &str = "path line  at -3.5 0 0  at 3.5 0 0
box min -3.2 -0.4 0.1  max -2.2 0.4 1  texture metal  entity train
entity train  name train  path line  axles 0.5
entity stop  path line  at \"0 0 0\"
box min 2 -1 0  max 2.2 1 2  texture tiles
";

const RED: [u8; 3] = [255, 50, 40];

#[test]
fn a_slider_moves_a_train_along_its_path_until_it_is_let_go() {
    let text = format!("{ROOM}{TRAIN}");
    let mut project = Project::with_map("path-ride", &text);
    let mut events = menu(3, "View", "2D views");
    events.extend(left(20, on("train train")));
    let mouse = |pressed| Event::MouseButton {
        button: MouseButton::Left,
        pressed,
    };
    let to = |[x, y]: [f32; 2]| Event::PointerMoved { x, y };
    events.extend([
        (40, to(beside("Ride", 40.0))),
        (41, mouse(true)),
        (43, to(beside("Ride", 80.0))),
        (60, mouse(false)),
        (61, to(above([0.0, 2.5], true))),
    ]);
    let (maps, pictures) = play(&mut project, &[38, 58, 80], events, "ride");
    assert_eq!(maps, [&*text; 3]);
    // The path is red at the wall, in all views.
    for view in [IN_3D, ABOVE, FRONT] {
        assert!(count(&pictures[0], view, RED) > 5, "{view:?}");
    }
    let [before, during, after] = &pictures[..] else {
        panic!();
    };
    assert!(difference(before, during) > 500);
    assert!(difference(before, after) < 100);
}

#[test]
fn shapes_are_put_on_a_path_as_a_train() {
    let text = format!("{ROOM}{LINE}box min -1 1 1  max 0 1.5 1.5  texture metal\n");
    let mut project = Project::with_map("path-put-on", &text);
    let mut events = menu(3, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(20, above([-0.5, 1.25], false)));
    events.extend(left(30, on("Put on path")));
    events.extend(left(36, on("line")));
    let (maps, _) = play(&mut project, &[29, 34, 60], events, "put-on");
    assert_eq!(maps[0], text);
    let new = maps[2].strip_prefix(&format!("{ROOM}{LINE}")).unwrap();
    // On the rail, whose upper side is 20 cm above the floor.
    assert!(
        new.contains("box min -1 -2.25 0.2  max 0 -1.75 0.7  texture metal  entity "),
        "{new}"
    );
    assert!(
        new.contains("entity train ") && new.contains("path line"),
        "{new}"
    );
}
