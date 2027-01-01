// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The handles of a tool that move, rotate and scale, and its label, as the window shows
//! them. A module that only this test has adds the tool.

mod editor;

use editor::*;
use editor_api::{Action, Gizmo, GizmoKind, Line, Motion, Mouse, Open, Part, Request, Tool, Tools};
use glam::Vec3;
use modules::{Module, RegisterError, Registry};
use platform_api::{Event, Key};
use render_api::Image;

const ROOM: &str = "isotope-map 1
ambient 90 90 90
spawn at 1.2 -2.7 0  facing 115
box min -4 -3 -0.5  max 4 3 0  texture tiles
box min -4 3 0  max 4 3.2 3  texture tiles
light at -1 0 2  color 255 255 255  brightness 2  radius 12
";
const AT: Vec3 = Vec3::new(0.0, 0.0, 0.8);

/// Those of the arrow along X, of the one along Z, and of what is under the pointer.
const RED: [u8; 3] = [240, 72, 72];
const BLUE: [u8; 3] = [72, 140, 255];
const YELLOW: [u8; 3] = [255, 222, 50];

struct Sample(GizmoKind);

impl Module for Sample {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "sample_gizmo",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Tools>().0.push(Box::new(Handles {
            gizmo: Gizmo::new(AT, self.0),
            held: None,
            by: Vec3::ZERO,
        }));
        Ok(())
    }
}

/// Moves only its own handles.
struct Handles {
    gizmo: Gizmo,
    held: Option<(Part, Mouse)>,
    by: Vec3,
}

impl Tool for Handles {
    fn name(&self) -> &str {
        "Handles"
    }

    fn hint(&self) -> &str {
        "Shows handles"
    }

    fn next_step(&self, _: &Open) -> String {
        "Drag one.".into()
    }

    fn mouse(&mut self, mouse: &Mouse, _: &Open, _: &mut Vec<Request>) {
        match (mouse.action, self.held) {
            (Action::Press, _) => self.held = self.gizmo.pick(mouse).map(|part| (part, *mouse)),
            (Action::Drag, Some((part, from))) => {
                if let Some(Motion::Move(by)) = self.gizmo.motion(part, &from, mouse) {
                    self.by = by;
                }
            }
            (Action::Release, _) => {
                self.held = None;
                self.gizmo.at += std::mem::take(&mut self.by);
            }
            _ => {}
        }
    }

    fn draw(&self, _: &Open, _: &mut Vec<Line>) {}

    fn gizmo(&self, _: &Open) -> Option<(Gizmo, Option<Part>)> {
        let at = self.gizmo.at + self.by;
        Some((Gizmo { at, ..self.gizmo }, self.held.map(|(part, _)| part)))
    }

    fn label(&self, _: &Open) -> Option<(Vec3, String)> {
        let [x, y, z] = self.by.to_array();
        let text = format!("{x:.2}  {y:.2}  {z:.2} m");
        self.held.map(|_| (self.gizmo.at + self.by, text))
    }
}

/// Plays the events after the tool was chosen with the 2D views, and returns a picture
/// before each of the frames.
fn play(test: &str, kind: GizmoKind, frames: &[u32], added: Vec<(u32, Event)>) -> Vec<Image> {
    let name = format!("gizmo-{test}");
    let mut project = Project::with_map(&name, ROOM);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(12, on("Handles")));
    events.extend(added);
    let mut found = Vec::new();
    let last = frames.last().unwrap() + 1;
    let modules: [&dyn Module; 1] = [&Sample(kind)];
    project.open_adding(&modules, Some("game"), last, events, |_, frame, editor| {
        if frames.contains(&frame) {
            let image = picture(editor);
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&image, &format!("{folder}/{name}-{frame}.png"));
            }
            found.push(image);
        }
    });
    found
}

/// The left, top, right and bottom of everything in a color. None if there is nothing.
fn bounds(image: &Image, color: [u8; 3], view: [usize; 4]) -> Option<[usize; 4]> {
    let [left, top, right, bottom] = view;
    let places = (top..bottom).flat_map(|y| (left..right).map(move |x| [x, y]));
    let is_same = |[x, y]: &[usize; 2]| {
        let i = (y * image.width as usize + x) * 4;
        image.rgba[i..i + 3]
            .iter()
            .zip(color)
            .all(|(a, b)| a.abs_diff(b) <= 3)
    };
    places.filter(is_same).fold(None, |found, [x, y]| {
        let [left, top, right, bottom] = found.unwrap_or([x, y, x, y]);
        Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
    })
}

/// Of the arrow along Z in the 3D view.
fn height(image: &Image) -> usize {
    let [_, top, _, bottom] = bounds(image, BLUE, IN_3D).expect("no arrow");
    bottom - top
}

fn width(image: &Image, view: [usize; 4]) -> usize {
    let [left, _, right, _] = bounds(image, RED, view).expect("no arrow");
    right - left
}

#[test]
fn a_gizmo_is_as_large_in_every_view_however_close_the_camera_is() {
    let [x, y] = above([1.0, 1.0], false);
    let key = |pressed| Event::Key {
        key: Key::Letter('W'),
        pressed,
    };
    let found = play(
        "size",
        GizmoKind::Move,
        &[20, 60],
        vec![
            (25, Event::PointerMoved { x, y }),
            (26, Event::Scrolled { dx: 0.0, dy: 100.0 }),
            (40, Event::PointerMoved { x: 500.0, y: 200.0 }),
            (41, key(true)),
            (44, key(false)),
        ],
    );
    for image in &found {
        for view in [ABOVE, FRONT] {
            // From where the arrow begins to its end, without the dark edge.
            assert!(
                (70..=78).contains(&width(image, view)),
                "{}",
                width(image, view)
            );
        }
    }
    let [far, near] = [0, 1].map(|i| height(&found[i]));
    assert!(far.abs_diff(near) <= 4 && far > 65, "{far}, {near}");
    assert_ne!(found[0].rgba, found[1].rgba);
}

#[test]
fn a_part_lights_up_under_the_pointer_and_moves_with_it() {
    let [x, y] = above([0.0, 0.0], false);
    let from = [x + 70.0, y];
    let mut events = vec![(
        20,
        Event::PointerMoved {
            x: from[0],
            y: from[1],
        },
    )];
    events.extend(drag(30, from, [from[0] + 60.0, y + 30.0]));
    let found = play("drag", GizmoKind::Move, &[19, 29, 34, 50], events);
    let yellow = |i: usize, view| bounds(&found[i], YELLOW, view);
    for view in [ABOVE, FRONT, IN_3D] {
        assert_eq!(yellow(0, view), None);
        assert!(yellow(1, view).is_some() && yellow(2, view).is_some());
    }
    // The pointer has left the handle, but still holds it.
    let [start, _, _, row] = yellow(1, ABOVE).unwrap();
    assert_eq!(
        yellow(2, ABOVE).map(|[left, _, _, row]| [left, row]),
        Some([start + 60, row])
    );
    assert_eq!(yellow(3, ABOVE), None);
    assert!(bounds(&found[3], RED, ABOVE).unwrap()[0].abs_diff(start + 60) <= 1);
}

#[test]
fn rings_and_cubes_are_in_every_view() {
    for kind in [GizmoKind::Rotate, GizmoKind::Scale] {
        let found = play(&format!("{kind:?}"), kind, &[20], Vec::new());
        assert!(bounds(&found[0], BLUE, IN_3D).is_some());
        let ring = bounds(&found[0], BLUE, ABOVE);
        // From above, the ring around Z is there and the line along Z is not.
        assert_eq!(ring.is_some(), kind == GizmoKind::Rotate);
        if let Some([left, top, right, bottom]) = ring {
            assert!((right - left).abs_diff(181) <= 4 && (bottom - top).abs_diff(181) <= 4);
        }
    }
}

const CRATE: &str = "box min 1 0 0  max 2 1 1  texture crate";
const DOOR: &str = "entity door  name hall  move \"0 0 1\"
box min -3 0 0  max -2 0.5 2  texture metal  entity hall
box min -2 0 0  max -1 0.5 2  texture metal  entity hall
";

fn letter(at: u32, letter: char) -> Vec<(u32, Event)> {
    press(at, Key::Letter(letter))
}

#[test]
fn select_moves_turns_and_scales_a_box_with_keys_and_the_mouse() {
    let text = format!("{ROOM}{CRATE}\n");
    let mut project = Project::with_map("select-box", &text);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(12, on("Select")));
    events.extend(left(16, above([1.5, 0.5], false)));
    let [x, y] = above([1.5, 0.5], false);
    // Escape takes the first drag back.
    let mut cancelled = drag(20, [x + 60.0, y], [x + 200.0, y]);
    cancelled.insert(4, (24, key(Key::Escape, true)));
    events.extend(cancelled);
    // While the camera flies, the letter is not for the tool.
    let [far_x, far_y] = [450.0, 150.0];
    events.push((28, Event::PointerMoved { x: far_x, y: far_y }));
    let right = |pressed| Event::MouseButton {
        button: platform_api::MouseButton::Right,
        pressed,
    };
    events.push((29, right(true)));
    events.extend(letter(30, 'E'));
    events.push((31, right(false)));
    // Back by one metre on the arrow along X.
    let metre = above([1.0, 0.0], false)[0] - above([0.0, 0.0], false)[0];
    events.extend(drag(35, [x + 60.0, y], [x + 60.0 - metre, y]));
    events.extend(letter(50, 'E'));
    let [x, y] = above([0.5, 0.5], true);
    let ring = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [x + 90.0 * cos, y - 90.0 * sin]
    };
    events.extend(drag(55, ring(0.0), ring(31.0)));
    events.extend(letter(70, 'R'));
    // The cube in the middle, twice as large for 90 points.
    events.extend(drag(75, [x, y], [x + 90.0, y]));
    let maps = project.maps_at(&[33, 49, 69, 90], events, "select-box");
    let line = |i: usize| maps[i].lines().last().unwrap().to_owned();
    assert_eq!(line(0), CRATE);
    assert_eq!(line(1), CRATE.replace("1 0 0  max 2", "0 0 0  max 1"));
    let turned = line(1) + "  turn 30";
    assert_eq!(line(2), turned);
    let large = "box min -0.5 -0.5 -0.5  max 1.5 1.5 1.5  texture crate  turn 30";
    assert_eq!(line(3), large);
}

#[test]
fn an_entity_from_the_list_moves_with_all_of_its_shapes() {
    let text = format!("{ROOM}{DOOR}");
    let mut project = Project::with_map("select-door", &text);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(12, on("Select")));
    events.extend(left(16, on("door hall")));
    let [x, y] = above([-2.0, 0.25], false);
    let metre = above([1.0, 0.0], false)[0] - above([0.0, 0.0], false)[0];
    events.extend(drag(25, [x + 60.0, y], [x + 60.0 + metre, y]));
    events.extend(drag(45, [x + 60.0 + metre, y], [x + 60.0, y]));
    let maps = project.maps_at(&[24, 44, 65], events, "select-door");
    let moved = text
        .replace("min -2 0 0  max -1", "min -1 0 0  max 0")
        .replace("min -3 0 0  max -2", "min -2 0 0  max -1");
    assert_eq!(maps[..], [text.clone(), moved, text]);
}
