// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A module that only this test has adds a panel, a menu entry and a tool to the
//! window.

use commands::Call;
use editor_api::{
    Action, At, Line, MenuEntries, MenuEntry, Mouse, Open, Panel, Panels, Request, Tool, Tools,
    egui,
};
use glam::Vec3;
use isotope_editor::window::Editor;
use modules::{Module, RegisterError, Registry};
use platform_api::{
    App, AppResult, Event, Flow, Key, MouseButton, Platform, Window, WindowOptions,
};
use platform_test::Scripted;
use render_api::Image;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const BOX: &str = "box min 1 1 0  max 2 2 1  texture crate";
/// Nothing else in the window has this color.
const PINK: [u8; 3] = [255, 0, 255];
/// Width of the squares that the panel draws.
const SQUARE: usize = 8;

struct SampleModule;

impl Module for SampleModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "sample_panel",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let panel = Sample {
            text: String::new(),
        };
        registry.slot::<Panels>().0.push(Box::new(panel));
        registry.slot::<MenuEntries>().0.push(MenuEntry {
            name: "Add a box".into(),
            request: Box::new(|open| add(open, BOX.into())),
        });
        let tool = BoxTool { corners: None };
        registry.slot::<Tools>().0.push(Box::new(tool));
        Ok(())
    }
}

fn add(open: &Open, line: String) -> Request {
    Request {
        command: "edit-map".into(),
        input: json!({
            "folder": open.folder, "map": open.map_name, "revision": open.revision,
            "edits": [{ "line": 2, "insert": [line] }],
        }),
    }
}

/// Makes a box on the floor, from where the button is pressed to where it is
/// released.
struct BoxTool {
    corners: Option<[Vec3; 2]>,
}

impl Tool for BoxTool {
    fn name(&self) -> &str {
        "Box"
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        assert!(mouse.reach > 0.0 && open.map.is_some());
        let at = match mouse.at {
            At::Ray { from, direction } => from - direction * (from.z / direction.z),
            At::Flat { point, along } => {
                assert_eq!((along, point.z), (2, 0.0));
                point
            }
        };
        match (mouse.action, &mut self.corners) {
            (Action::Press, corners) => *corners = Some([at, at]),
            (Action::Drag, Some([_, end])) => *end = at,
            (Action::Release, corners) => {
                let [a, b] = corners.take().unwrap();
                let (min, max) = (a.min(b), a.max(b) + Vec3::Z);
                let line = format!("box min {min} max {max} texture crate");
                requests.push(add(open, line.replace(['[', ',', ']'], "")));
            }
            _ => {}
        }
    }

    fn draw(&self, _: &Open, lines: &mut Vec<Line>) {
        let [r, g, b] = PINK;
        let color = egui::Color32::from_rgb(r, g, b);
        lines.extend(self.corners.map(|ends| Line { ends, color }));
    }
}

struct Sample {
    text: String,
}

impl Panel for Sample {
    fn name(&self) -> &str {
        "Sample"
    }

    /// One pink square for each shape of the map, two buttons and a text field.
    fn draw(&mut self, ui: &mut egui::Ui, open: &Open, requests: &mut Vec<Request>) {
        let Some(map) = open.map else {
            return;
        };
        assert_eq!((open.folder, open.map_name), ("game", "maps/start.map"));
        let [r, g, b] = PINK;
        ui.horizontal_wrapped(|ui| {
            for _ in &map.brushes {
                let size = egui::vec2(SQUARE as f32, SQUARE as f32);
                let (place, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let place = place.round();
                ui.painter()
                    .rect_filled(place, 0.0, egui::Color32::from_rgb(r, g, b));
            }
        });
        let size = [120.0, 30.0];
        if ui.add_sized(size, egui::Button::new("Add a box")).clicked() {
            requests.push(add(open, BOX.into()));
        }
        if ui.add_sized(size, egui::Button::new("Fail")).clicked() {
            requests.push(Request {
                command: "no-such-command".into(),
                input: json!({}),
            });
        }
        ui.text_edit_singleline(&mut self.text);
    }
}

/// Draws only when a real window would.
struct Watched<F> {
    editor: Editor,
    frame: u32,
    has_news: bool,
    at: F,
}

impl<F: FnMut(u32, &mut Editor)> App for Watched<F> {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.editor.start(window)
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.has_news = true;
        self.editor.event(window, event)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        if !self.editor.is_loading() {
            (self.at)(self.frame, &mut self.editor);
            self.frame += 1;
        }
        let must_draw = self.editor.rest(now)?.is_zero();
        if std::mem::take(&mut self.has_news) || must_draw {
            return self.editor.frame(window, now);
        }
        Ok(Flow::Continue)
    }

    fn is_loading(&self) -> bool {
        self.editor.is_loading()
    }
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn click(at: u32, x: f32, y: f32) -> [(u32, Event); 3] {
    let press = |pressed| Event::MouseButton {
        button: MouseButton::Left,
        pressed,
    };
    [
        (at, Event::PointerMoved { x, y }),
        (at + 1, press(true)),
        (at + 2, press(false)),
    ]
}

fn squares(image: &Image) -> usize {
    let pixels = image.rgba.as_chunks::<4>().0.iter();
    pixels.filter(|pixel| pixel[..3] == PINK).count() / (SQUARE * SQUARE)
}

/// Of the errors at the bottom.
fn red(image: &Image) -> usize {
    let bottom = &image.rgba[600 * image.width as usize * 4..];
    let is_red = |p: &&[u8; 4]| p[0] > 200 && p[1] < 60 && p[2] < 60;
    bottom.as_chunks::<4>().0.iter().filter(is_red).count()
}

/// Runs the window with the sample module and a new project. `at` runs before each
/// of the frames, of which there are ten for each second, with the text of the map.
fn run(
    test: &str,
    frames: u32,
    events: Vec<(u32, Event)>,
    mut at: impl FnMut(u32, &mut dyn FnMut() -> Image, &str),
) {
    let name = format!("isotope-panels-{}-{test}", std::process::id());
    let folder = Folder(std::env::temp_dir().join(name));
    fs::create_dir(&folder.0).unwrap();
    // Before the others, so that its tool is the first.
    let mut list: Vec<&dyn Module> = vec![&SampleModule];
    list.extend(isotope_editor::MODULES);
    let mut registry = modules::assemble(&list).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    let call = Call {
        command: "create-project",
        input: json!({ "folder": "game", "author": "Ada" }),
        confirmed: false,
    };
    let mut context = isotope_editor::context(folder.0.clone());
    commands.run(&mut context, call).unwrap();
    let map = folder.0.join("game/maps/start.map");
    let at = |frame, editor: &mut Editor| {
        let mut picture = || {
            let picture = editor.capture().unwrap().unwrap();
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&picture, &format!("{folder}/{test}-{frame}.png"));
            }
            picture
        };
        at(frame, &mut picture, &fs::read_to_string(&map).unwrap());
    };
    let editor = Editor::open(
        &mut registry,
        commands,
        Some("game".into()),
        folder.0.clone(),
    );
    let mut watched = Watched {
        editor: editor.unwrap(),
        frame: 0,
        has_news: false,
        at,
    };
    let platform = Scripted {
        frame_time: Duration::from_millis(100),
        frames,
        events,
        scale: 1.0,
    };
    let options = WindowOptions {
        title: String::new(),
        width: 1280,
        height: 720,
        icon: None,
    };
    Box::new(platform).run(options, &mut watched).unwrap();
}

#[test]
fn a_module_adds_a_panel_whose_button_runs_a_command() {
    let mut events = Vec::new();
    events.extend(click(10, 596.0, 14.0));
    // The last of the list, after those of the window itself.
    events.extend(click(15, 590.0, 120.0));
    events.extend(click(30, 1120.0, 122.0));
    events.extend(click(50, 1120.0, 156.0));
    // Where people write, Ctrl+Z is not for the map.
    events.extend(click(60, 1120.0, 186.0));
    let key = |key, pressed| Event::Key { key, pressed };
    events.push((65, key(Key::Control, true)));
    events.push((65, Event::Shortcut('Z')));

    let mut pictures = Vec::new();
    run("panel", 80, events, |frame, picture, map| {
        if [9, 29, 49, 59, 79].contains(&frame) {
            pictures.push(picture());
            assert_eq!(map.contains(BOX), frame > 30, "frame {frame}");
        }
    });
    let [closed, open, changed, failed, _] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert_eq!(squares(closed), 0);
    assert!(squares(open) > 0);
    assert_eq!(squares(changed), squares(open) + 1);
    assert_eq!(red(changed), 0);
    assert!(red(failed) > 20);
}

#[test]
fn a_menu_entry_of_a_module_runs_a_command() {
    let mut events = click(10, 660.0, 14.0).to_vec();
    events.extend(click(20, 660.0, 42.0));
    run("menu", 40, events, |frame, picture, map| {
        if [19, 39].contains(&frame) {
            picture();
        }
        assert_eq!(map.contains(BOX), frame > 22, "frame {frame}");
    });
}

fn drag(at: u32, from: [f32; 2], to: [f32; 2]) -> [(u32, Event); 5] {
    let [move_to, press, release] = click(at, from[0], from[1]);
    let [x, y] = to;
    let end = Event::PointerMoved { x, y };
    // It may leave the view on its way.
    let outside = Event::PointerMoved { x: 100.0, y: 400.0 };
    [
        move_to,
        press,
        (at + 2, outside),
        (at + 3, end),
        (at + 6, release.1),
    ]
}

#[test]
fn a_tool_of_a_module_gets_the_mouse_and_draws_in_every_view() {
    const TOOL: [f32; 2] = [67.0, 40.0];
    const ABOVE: [[f32; 2]; 2] = [[950.0, 150.0], [1050.0, 250.0]];
    let mut events = Vec::new();
    // Before it is chosen, the mouse does nothing there.
    events.extend(drag(5, [600.0, 500.0], [900.0, 600.0]));
    events.extend(click(15, TOOL[0], TOOL[1]));
    events.extend(drag(20, [600.0, 500.0], [900.0, 600.0]));
    events.extend(click(40, 1262.0, 14.0));
    events.extend(drag(50, ABOVE[0], ABOVE[1]));
    // Put away again, the button moves the view.
    events.extend(click(70, TOOL[0], TOOL[1]));
    events.extend(drag(80, ABOVE[0], ABOVE[1]));

    let (mut maps, mut pictures) = (Vec::new(), Vec::new());
    run("tool", 100, events, |frame, picture, map| {
        if [4, 14, 24, 39, 54, 69, 99].contains(&frame) {
            maps.push(map.to_owned());
            pictures.push(picture());
        }
    });
    let pink = |i: usize, [left, right]: [usize; 2], [top, bottom]: [usize; 2]| {
        let image: &Image = &pictures[i];
        let rows = image.rgba.chunks(image.width as usize * 4);
        let rows = rows.skip(top).take(bottom - top);
        let pixels = rows.flat_map(|row| &row.as_chunks::<4>().0[left..right]);
        pixels.filter(|p| p[..3] == PINK).count()
    };
    let all = ([0, 1280], [0, 720]);
    // While the button is held, and not after that.
    for (i, is_drawn) in [false, false, true, false, true, false, false]
        .iter()
        .enumerate()
    {
        assert_eq!(pink(i, all.0, all.1) > 200, *is_drawn, "picture {i}");
    }
    // The one in the view from above is in the others too, also in 3D.
    let (left, right) = ([240, 750], [770, 1280]);
    let (top, bottom) = ([60, 350], [390, 680]);
    for (across, down) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
        assert!(pink(4, across, down) > 50, "{across:?} {down:?}");
    }
    assert_eq!(maps[0], maps[1]);
    let boxes = |i: usize| -> Vec<Vec<f32>> {
        let new = maps[i].lines().filter(|line| !maps[0].contains(*line));
        let numbers = |line: &str| line.split(' ').filter_map(|n| n.parse().ok()).collect();
        new.map(numbers).collect()
    };
    assert_eq!((boxes(2).len(), boxes(3).len(), boxes(5).len()), (0, 1, 2));
    // The other one is as wide as it is long, because the pointer moved like that.
    let square = &boxes(5)[0];
    let size = [3, 4].map(|i| square[i] - square[i - 3]);
    assert!(
        (size[0] / size[1] - 1.0).abs() < 0.01 && size[0] > 0.5,
        "{square:?}"
    );
    assert_eq!(maps[5], maps[6]);
    assert_ne!(pictures[5].rgba, pictures[6].rgba);
}

fn save(image: &Image, path: &str) {
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&image.rgba).unwrap();
}
