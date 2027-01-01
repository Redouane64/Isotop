// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! An agent sees what the person sees in the window, and shows the person something there.

mod connection;
mod editor;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use commands::Call;
use connection::Connection;
use editor::*;
use isotope_editor::window::Editor;
use platform_api::{Event, Key, MouseButton};
use render_api::Image;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Duration;

const AGENTS: (&str, &str) = ("Agents", "Let agents connect");

/// What the terminal shows in each test.
static TERMINALS: [Mutex<Vec<u8>>; 9] = [const { Mutex::new(Vec::new()) }; 9];

struct Terminal<const TEST: usize>;

impl<const TEST: usize> Write for Terminal<TEST> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        TERMINALS[TEST].lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn invited(test: usize) -> Connection {
    loop {
        let text = String::from_utf8(TERMINALS[test].lock().unwrap().clone()).unwrap();
        let after = |mark: &str| Some(text.split_once(mark)?.1.split_once('\n')?.0.to_string());
        // The text ends with this.
        if text.ends_with("Ctrl+C.\n") {
            return Connection {
                url: after("  address  ").unwrap(),
                secret: after("  header   Authorization: Bearer ").unwrap(),
            };
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

type Answer = Option<(Value, Value)>;

/// Calls one command after another, while the window goes on.
#[derive(Default)]
struct Calls {
    going: Option<JoinHandle<Answer>>,
    answers: Vec<Answer>,
}

impl Calls {
    fn start(&mut self, test: usize, command: &'static str, input: Value) {
        assert!(self.going.is_none(), "{command} came too early");
        let call = move || invited(test).call(command, input);
        self.going = Some(std::thread::spawn(call));
    }

    /// Only for a call that needs nothing from the window. Windows takes two seconds to
    /// say that nobody listens.
    fn wait(&mut self) {
        let answer = self.going.take().map(|call| call.join().unwrap());
        self.answers.extend(answer);
    }

    /// Before each frame. The agent has the time of the real world.
    fn follow(&mut self) {
        if self.going.is_some() {
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(call) = self.going.take_if(|call| call.is_finished()) {
            self.answers.push(call.join().unwrap());
        }
    }
}

/// The picture of an answer.
fn seen(answer: &Answer) -> Image {
    let (result, text) = answer.as_ref().unwrap();
    assert_eq!(result["isError"], false, "{text}");
    let data = result["content"][2]["data"].as_str().unwrap();
    read(&BASE64_STANDARD.decode(data).unwrap())
}

fn read(png: &[u8]) -> Image {
    let mut reader = png::Decoder::new(io::Cursor::new(png)).read_info().unwrap();
    let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgb).unwrap();
    let pixels = rgb.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]);
    Image {
        width: info.width,
        height: info.height,
        rgba: pixels.collect(),
    }
}

/// The share of pixels that differ if `part` lies at a place of `whole`.
fn differing(whole: &Image, part: &Image, [left, top]: [u32; 2]) -> f64 {
    let row = |image: &Image, x: u32, y: u32| {
        let start = ((y * image.width + x) * 4) as usize;
        image.rgba[start..start + part.width as usize * 4].to_vec()
    };
    let far = |(a, b): (&[u8], &[u8])| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 12);
    let differ = (0..part.height).map(|y| {
        let (a, b) = (row(whole, left, top + y), row(part, 0, y));
        a.chunks(4)
            .zip(b.chunks(4))
            .filter(|pair| far(*pair))
            .count()
    });
    differ.sum::<usize>() as f64 / f64::from(part.width * part.height)
}

/// Where a picture was cut out of the window, whose panels are on both sides.
fn place(window: &Image, part: &Image) -> [u32; 2] {
    let left = MAP_LEFT.round() as u32;
    let tops = 0..=window.height - part.height;
    let place = tops.map(|top| [left, top]);
    let mut place = place.filter(|at| differing(window, part, *at) < 0.001);
    place.next().expect("the picture is no part of the window")
}

fn keep(image: &Image, name: &str) {
    if let Ok(folder) = std::env::var("PICTURES") {
        save(image, &format!("{folder}/view-{name}.png"));
    }
}

fn connect<const TEST: usize>(editor: &mut Editor) {
    let assemble = || modules::assemble(isotope_editor::MODULES);
    editor.connect_with(assemble, || Box::new(Terminal::<TEST>));
}

#[test]
fn an_agent_sees_where_the_person_flew_and_changes_what_is_there() {
    let mut events = menu(3, AGENTS.0, AGENTS.1);
    // To the door, which is to the left of where the player starts, and down.
    let [x, y] = MIDDLE;
    let right = |pressed| Event::MouseButton {
        button: MouseButton::Right,
        pressed,
    };
    events.extend([
        (10, Event::PointerMoved { x, y }),
        (11, right(true)),
        (
            12,
            Event::MouseMoved {
                dx: -65.0,
                dy: 60.0,
            },
        ),
        (13, key(Key::Letter('W'), true)),
        (16, key(Key::Letter('W'), false)),
        (17, right(false)),
        // Onto the floor.
        (18, Event::PointerMoved { x, y: y + 200.0 }),
    ]);
    // After everything else, the agents are sent away.
    events.extend(menu(150, AGENTS.0, AGENTS.1));
    let mut project = Project::new("view-flown");
    let (mut calls, mut window) = (Calls::default(), None);
    let mut revision = Value::Null;
    project.open(170, events, |project, frame, editor| {
        calls.follow();
        match frame {
            0 => connect::<0>(editor),
            25 => {
                window = Some(picture(editor));
                calls.start(0, "show-view", json!({}));
            }
            55 => {
                let (_, view) = calls.answers[0].as_ref().unwrap();
                let line = &view["middle"]["line"];
                let higher = "box min 1 6 0  max 2 6.2 2.5  texture metal  entity hall";
                let edits = json!([{ "line": line, "remove": 1, "insert": [higher] }]);
                let input = json!({
                    "folder": view["folder"], "map": view["map"],
                    "revision": view["revision"], "edits": edits,
                });
                calls.start(0, "edit-map", input);
            }
            80 => {
                // The agent gets this, or hears that it is not there yet.
                project.add("light at 1 1 1  color 9 9 9  brightness 1  radius 2");
                let map = json!({ "folder": "game", "map": "maps/test.map" });
                revision = project.run("read-map", map)["revision"].clone();
                calls.start(0, "show-view", json!({}));
            }
            110 => project.write_map("isotope-map 1\nbox min 0 0\n"),
            // By now, the window has tried to read it.
            118 => calls.start(0, "show-view", json!({})),
            165 => {
                // By the clock of the wall, until the thread of the agents ends.
                std::thread::sleep(Duration::from_millis(1500));
                calls.start(0, "show-view", json!({}));
                calls.wait();
            }
            _ => {}
        }
    });
    let [first, edited, second, broken, off] = &calls.answers[..] else {
        panic!("{} answers", calls.answers.len());
    };
    let (window, part) = (window.unwrap(), seen(first));
    keep(&window, "window");
    keep(&part, "flown");
    let at = place(&window, &part);
    assert!(at[0] > 100 && at[1] > 20, "it shows panels: {at:?}");

    let view = &first.as_ref().unwrap().1;
    assert_eq!(view["map"], "maps/test.map");
    assert_eq!(view["is_newest"], true);
    assert_eq!(view["is_light_final"], true);
    assert_eq!(view["selection"], json!([]));
    assert!(view["pitch"].as_f64().unwrap() < -5.0, "{view}");
    assert!(view["position"][1].as_f64().unwrap() > 3.0, "{view}");
    let door = MAP.lines().position(|line| line.starts_with("box min 1 6"));
    let door = door.unwrap() + 1;
    let middle = &view["middle"];
    assert_eq!(middle["line"], door);
    assert_eq!(middle["kind"], "shape");
    assert_eq!(middle["text"], MAP.lines().nth(door - 1).unwrap());
    assert_eq!(middle["entity"]["name"], "hall");
    assert_eq!(middle["texture"], "metal");
    assert_eq!(middle["side"], "-y");
    assert_eq!(middle["point"][1], 6.0);
    assert_eq!(view["pointer"]["texture"], "ground");
    assert_eq!(view["pointer"]["point"][2], 0.0);

    // The same place, taken with what the agent knows now. The change of the map came later.
    project.write_map(MAP);
    project.run(
        "screenshot",
        json!({
            "folder": view["folder"], "map": view["map"], "output": "game/same.png",
            "position": view["position"], "facing": view["facing"], "pitch": view["pitch"],
        }),
    );
    let same = read(&fs::read(project.workspace.join("game/same.png")).unwrap());
    keep(&same, "screenshot");
    let share = differing(&same, &part, at);
    assert!(share < 0.02, "{share}");

    let (result, text) = edited.as_ref().unwrap();
    assert_eq!(result["isError"], false, "{text}");
    let view = &second.as_ref().unwrap().1;
    let text = view["middle"]["text"].as_str().unwrap();
    assert!(text.contains("6.2 2.5"), "{text}");
    let is_newest = view["revision"] == revision;
    assert!(is_newest || view["is_newest"] == false, "{view}");
    let view = &broken.as_ref().unwrap().1;
    assert_eq!(view["is_newest"], false);
    assert!(
        view["problem"].as_str().unwrap().contains("line 2"),
        "{view}"
    );
    assert!(off.is_none());
}

#[test]
fn an_agent_sees_what_is_selected_and_no_menus() {
    let mut events = menu(3, AGENTS.0, AGENTS.1);
    events.extend(left(10, on("door hall")));
    events.push((14, Event::PointerMoved { x: 640.0, y: 5.0 }));
    // The menu lies over the 3D view.
    events.extend(left(50, on("Help")));
    events.extend(left(82, on("Help")));
    events.extend(menu(88, "View", "2D views"));
    let (width, height) = (160, 60);
    events.push((160, Event::Resized { width, height }));
    let mut project = Project::new("view-selected");
    let mut calls = Calls::default();
    let mut windows = Vec::new();
    project.open(190, events, |_, frame, editor| {
        calls.follow();
        match frame {
            0 => connect::<1>(editor),
            20 | 60 => {
                windows.push(picture(editor));
                calls.start(1, "show-view", json!({}));
            }
            100 => {
                windows.push(picture(editor));
                calls.start(1, "show-view", json!({}));
            }
            130 => calls.start(1, "show-view", json!({ "with_2d_views": true })),
            165 => calls.start(1, "show-view", json!({})),
            _ => {}
        }
    });
    let [plain, menu, small, all, tiny] = &calls.answers[..] else {
        panic!("{} answers", calls.answers.len());
    };
    for (i, window) in windows.iter().enumerate() {
        keep(window, &format!("window-{i}"));
    }
    let view = &plain.as_ref().unwrap().1;
    assert_eq!(view["selected_count"], 1);
    let selected = &view["selection"][0];
    assert_eq!(selected["kind"], "entity");
    assert_eq!(selected["line"], 7);
    assert_eq!(selected["entity"]["type"], "door");
    // The person sees the menu, and the agent does not.
    let (without, with) = (seen(plain), seen(menu));
    keep(&with, "menu");
    let at = place(&windows[0], &without);
    assert!(differing(&windows[1], &with, at) > 0.01);
    assert_same(&without, &with);

    let (small, all) = (seen(small), seen(all));
    keep(&small, "small");
    keep(&all, "all");
    assert_eq!([all.width, all.height], [without.width, without.height]);
    assert!(small.width * 2 <= all.width && small.height * 2 <= all.height);
    place(&windows[2], &all);
    let (result, error) = tiny.as_ref().unwrap();
    assert_eq!(result["isError"], true);
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("so small"), "{message}");
}

#[test]
fn an_agent_sees_the_map_although_something_covers_the_window() {
    let mut project = Project::new("view-covered");
    project.covered = Some(20..60);
    let mut calls = Calls::default();
    let mut answered = None;
    project.open(65, menu(3, AGENTS.0, AGENTS.1), |_, frame, editor| {
        calls.follow();
        answered = answered.or((!calls.answers.is_empty()).then_some(frame));
        match frame {
            0 => connect::<8>(editor),
            25 => calls.start(8, "show-view", json!({})),
            _ => {}
        }
    });
    assert!(answered.is_some_and(|frame| frame < 60), "{answered:?}");
    assert!(seen(&calls.answers[0]).width > 100);
}

#[test]
fn without_a_window_the_command_says_why() {
    let mut project = Project::new("view-alone");
    let call = Call {
        command: "show-view",
        input: json!({}),
        confirmed: false,
    };
    let error = project.commands.run(&mut project.context, call);
    let error = error.unwrap_err().to_string();
    assert!(error.contains("there is no window"), "{error}");
}

#[test]
fn an_agent_hears_of_the_ambient_light_although_a_tool_still_has_a_lamp() {
    let mut events = menu(3, AGENTS.0, AGENTS.1);
    events.extend(menu(12, "View", "2D views"));
    events.extend(left(20, on("Select")));
    events.extend(left(28, above_map([4.0, 4.0])));
    events.extend(write(45, on("Search entities"), "ambient"));
    events.extend(left(60, on("Ambient light")));
    let mut project = Project::new("view-ambient");
    let mut calls = Calls::default();
    project.open(95, events, |_, frame, editor| {
        calls.follow();
        match frame {
            0 => connect::<2>(editor),
            35 | 70 => calls.start(2, "show-view", json!({})),
            _ => {}
        }
    });
    let lines = calls.answers.iter().map(|answer| {
        let view = &answer.as_ref().unwrap().1;
        assert_eq!(view["selected_count"], 1);
        view["selection"][0]["line"].as_u64()
    });
    assert_eq!(lines.collect::<Vec<_>>(), [Some(6), Some(2)]);
}

#[test]
fn an_agent_hears_that_a_file_is_in_front_of_the_map() {
    let mut events = menu(3, AGENTS.0, AGENTS.1);
    events.extend(menu(12, "View", "2D views"));
    events.extend(menu(20, "View", "Files"));
    events.extend(left(30, on("isotope.toml")));
    events.extend(left(75, on("3D view")));
    let mut project = Project::new("view-file");
    let mut calls = Calls::default();
    project.open(105, events, |_, frame, editor| {
        calls.follow();
        match frame {
            0 => connect::<7>(editor),
            40 | 85 => calls.start(7, "show-view", json!({})),
            55 => calls.start(7, "show-in-view", show(json!({ "names": ["hall"] }))),
            _ => {}
        }
    });
    let [hidden, pointed, seen] = &calls.answers[..] else {
        panic!("{} answers", calls.answers.len());
    };
    assert!(error(hidden).contains("in front of the map"));
    assert!(error(pointed).contains("in front of the map"));
    done(seen);
}

/// An input of show-in-view for the open map.
fn show(more: Value) -> Value {
    let mut input = json!({ "folder": "game", "map": "maps/test.map" });
    let all = input.as_object_mut().unwrap();
    all.extend(more.as_object().unwrap().clone());
    input
}

fn revision(project: &mut Project) -> Value {
    let map = json!({ "folder": "game", "map": "maps/test.map" });
    project.run("read-map", map)["revision"].clone()
}

fn done(answer: &Answer) -> &Value {
    let (result, text) = answer.as_ref().unwrap();
    assert_eq!(result["isError"], false, "{text}");
    text
}

fn error(answer: &Answer) -> &str {
    let (result, error) = answer.as_ref().unwrap();
    assert_eq!(result["isError"], true, "{error}");
    error["message"].as_str().unwrap()
}

fn lines(answer: &Answer) -> Vec<u64> {
    let answer = done(answer);
    let things = answer["selection"].as_array().unwrap();
    assert_eq!(answer["selected_count"], things.len());
    let lines = things.iter().map(|thing| thing["line"].as_u64().unwrap());
    lines.collect()
}

#[test]
fn an_agent_selects_several_things_and_moves_the_view_there() {
    let mut events = menu(3, AGENTS.0, AGENTS.1);
    events.extend(left(12, on("Select")));
    events.extend(press(60, Key::Letter('X')));
    events.extend(left(75, on("door hall")));
    let mut project = Project::new("view-pointing");
    let mut calls = Calls::default();
    let (mut eyes, mut notes, mut pictures) = (Vec::new(), Vec::new(), Vec::new());
    let hostile = "this\u{202e}\n\u{1b}[2J wall";
    project.open(125, events, |project, frame, editor| {
        calls.follow();
        match frame {
            0 => connect::<3>(editor),
            20 => {
                let revision = revision(project);
                let input = json!({
                    "lines": [5, 6, 5], "names": ["hall"], "revision": revision, "say": hostile,
                });
                calls.start(3, "show-in-view", show(input));
            }
            // Less than a second later.
            26 => calls.start(3, "show-in-view", show(json!({ "names": ["hall"] }))),
            35 | 65 | 85 => calls.start(3, "show-view", json!({})),
            95 => {
                let input = json!({ "position": [4, 1, 2.5], "facing": 90, "pitch": -10 });
                calls.start(3, "show-in-view", show(input));
            }
            110 => {
                let input = json!({ "names": ["hall"], "look": false });
                calls.start(3, "show-in-view", show(input));
            }
            _ => {}
        }
        if [19, 33, 58, 72, 105, 120].contains(&frame) {
            eyes.push(editor.eye());
            notes.push(editor.note().map(String::from));
            pictures.push(picture(editor));
        }
    });
    assert_eq!(project.map(), MAP);
    let [
        pointed,
        too_soon,
        seen_then,
        seen_later,
        person,
        placed,
        still,
    ] = &calls.answers[..]
    else {
        panic!("{} answers", calls.answers.len());
    };
    keep(&pictures[1], "pointed");
    assert_eq!(lines(pointed), [5, 6, 7]);
    let things = &done(pointed)["selection"];
    let kinds = [0, 1, 2].map(|i| things[i]["kind"].as_str().unwrap());
    assert_eq!(kinds, ["shape", "light", "entity"]);
    assert_eq!(things[2]["entity"]["type"], "door");
    assert_eq!(things[2]["entity"]["name"], "hall");
    assert!(error(too_soon).contains("less than a second"));
    // The tool has them too, also after the person went on.
    assert_eq!(lines(seen_then), [5, 6, 7]);
    assert_eq!(lines(seen_later), [5, 6, 7]);
    assert_eq!(lines(person), [7]);

    let text = "An agent selected 3 things and moved the view: \
                this\\u{202e}\\n\\u{1b}[2J wall";
    let expected = [
        None,
        Some(text),
        Some(text),
        None,
        Some("An agent moved the view"),
        Some("An agent selected this"),
    ];
    assert_eq!(notes, expected.map(|text| text.map(String::from)));
    assert_eq!(done(pointed)["has_moved"], true);
    assert_eq!(
        done(pointed)["position"],
        done(seen_then)["position"],
        "the view shows another place"
    );
    assert!(eyes[0] != eyes[1] && eyes[1] == eyes[3]);
    assert_eq!(eyes[4], [4.0, 1.0, 2.5]);
    let placed = done(placed);
    assert_eq!(placed["facing"], 90.0);
    assert_eq!(placed["pitch"], -10.0);
    assert_eq!(done(still)["has_moved"], false);
    assert_eq!(eyes[5], eyes[4]);
    // The outlines went with the note.
    assert!(difference(&pictures[1], &pictures[3]) > 500);
}

#[test]
fn an_agent_never_takes_the_window_from_the_person() {
    let [x, y] = MIDDLE;
    let mouse = |button, pressed| Event::MouseButton { button, pressed };
    let mut events = menu(3, AGENTS.0, AGENTS.1);
    events.extend([
        (15, Event::PointerMoved { x, y }),
        (16, mouse(MouseButton::Right, true)),
        (30, mouse(MouseButton::Right, false)),
        (32, mouse(MouseButton::Left, true)),
        (45, mouse(MouseButton::Left, false)),
    ]);
    events.extend(write(48, on("Search entities"), "hall"));
    events.extend(press(65, Key::Escape));
    events.extend(left(67, on("Help")));
    events.extend(left(82, on("Help")));
    let allowed = "Let agents select and move the view";
    events.extend(menu(86, AGENTS.0, allowed));
    events.extend(menu(105, AGENTS.0, allowed));
    let mut project = Project::new("view-busy");
    let mut calls = Calls::default();
    let mut eyes = Vec::new();
    project.open(150, events, |project, frame, editor| {
        calls.follow();
        match frame {
            0 => connect::<4>(editor),
            20 | 35 | 55 | 72 | 95 => {
                eyes.push(editor.eye());
                calls.start(4, "show-in-view", show(json!({ "names": ["hall"] })));
            }
            115 => {
                let input = json!({ "folder": "game", "map": "maps/start.map", "say": "here" });
                calls.start(4, "show-in-view", input);
            }
            122 => {
                let input = json!({ "lines": [5], "revision": "old" });
                calls.start(4, "show-in-view", show(input));
            }
            129 => {
                let input = json!({ "lines": [5, 2], "revision": revision(project) });
                calls.start(4, "show-in-view", show(input));
            }
            136 => calls.start(4, "show-in-view", show(json!({ "names": ["gate"] }))),
            _ => {}
        }
        if frame > 10 {
            assert_eq!(editor.note(), None);
            assert_eq!(editor.eye(), eyes.first().copied().unwrap_or(editor.eye()));
        }
    });
    let expected = [
        "flying",
        "dragging",
        "writing",
        "menu open",
        "does not let agents",
        "has maps/test.map of game open",
        "changed since",
        "line 2 of maps/test.map is light of the world",
        "has the name \"gate\"",
    ];
    assert_eq!(calls.answers.len(), expected.len());
    for (answer, expected) in calls.answers.iter().zip(expected) {
        assert!(error(answer).contains(expected), "{}", error(answer));
    }
}

#[test]
fn an_agent_shows_a_model_and_sees_it() {
    let map = format!("{MAP}model drum at 6 3 0  scale 2  entity hall\n");
    let mut project = Project::with_map("view-model", &map);
    let folder = project.workspace.join("game/models");
    fs::create_dir_all(&folder).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(folder.join("drum.glb"), drum).unwrap();
    let mut calls = Calls::default();
    let mut events = menu(3, AGENTS.0, AGENTS.1);
    // With them, the camera looks at the middle of the 3D view.
    events.extend(menu(9, "View", "2D views"));
    project.open(45, events, |project, frame, editor| {
        calls.follow();
        match frame {
            0 => connect::<6>(editor),
            15 => {
                let input = json!({ "lines": [9], "revision": revision(project) });
                calls.start(6, "show-in-view", show(input));
            }
            30 => calls.start(6, "show-view", json!({})),
            _ => {}
        }
    });
    let [pointed, seen] = &calls.answers[..] else {
        panic!("{} answers", calls.answers.len());
    };
    assert_eq!(done(pointed)["has_moved"], true);
    let shown = &done(pointed)["selection"][0];
    // The camera looks at it.
    let middle = &done(seen)["middle"];
    for thing in [shown, middle] {
        assert_eq!(
            (&thing["line"], &thing["kind"]),
            (&9.into(), &"model".into())
        );
        assert_eq!(thing["entity"]["name"], "hall");
    }
    assert!(middle["texture"].is_null() && middle["side"].is_null());
}

#[test]
fn without_a_tool_an_agent_shows_what_it_just_added() {
    let events = menu(3, AGENTS.0, AGENTS.1);
    let mut project = Project::new("view-added");
    let mut calls = Calls::default();
    let mut notes = Vec::new();
    project.open(75, events, |project, frame, editor| {
        calls.follow();
        match frame {
            0 => connect::<5>(editor),
            15 => {
                project.add("box min 5 5 0  max 6 6 1  texture metal");
                let input = json!({ "lines": [5, 9], "revision": revision(project) });
                calls.start(5, "show-in-view", show(input));
            }
            // Every line moves down.
            35 => project.write_map(&project.map().replacen('\n', "\n# new\n", 1)),
            45 => calls.start(5, "show-view", json!({})),
            55 => {
                let input = json!({ "lines": [3], "revision": revision(project) });
                calls.start(5, "show-in-view", show(input));
            }
            65 => calls.start(5, "show-view", json!({})),
            _ => {}
        }
        if [34, 64].contains(&frame) {
            notes.push(editor.note().map(String::from));
        }
    });
    let [added, moved, world, seen] = &calls.answers[..] else {
        panic!("{} answers", calls.answers.len());
    };
    assert_eq!(lines(added), [5, 9]);
    assert_eq!(lines(moved), [6, 10]);
    assert_eq!(lines(world), [3]);
    assert_eq!(done(world)["selection"][0]["kind"], "light");
    // The ambient light has no place to look at.
    assert_eq!(done(world)["has_moved"], false);
    assert_eq!(lines(seen), [3]);
    let expected = [
        "An agent selected 2 things and moved the view",
        "An agent selected this",
    ];
    assert_eq!(notes, expected.map(|text| Some(text.into())));
}

#[test]
fn an_agent_must_say_what_to_show() {
    let mut project = Project::new("view-nothing");
    for (input, expected) in [
        (json!({}), "nothing to show"),
        (json!({ "say": "  " }), "nothing to show"),
        (json!({ "lines": [5] }), "need the revision"),
        (json!({ "names": ["hall"] }), "there is no window"),
        (json!({ "say": "x".repeat(201) }), "200"),
        (json!({ "lines": vec![5; 101], "revision": "x" }), "100"),
    ] {
        let call = Call {
            command: "show-in-view",
            input: show(input),
            confirmed: false,
        };
        let error = project.commands.run(&mut project.context, call);
        let error = error.unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}
