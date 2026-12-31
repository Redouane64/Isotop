// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A module that only this test has adds a panel to the window.

use commands::Call;
use editor_api::{Open, Panel, Panels, Request, egui};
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
        Ok(())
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
            requests.push(Request {
                command: "edit-map".into(),
                input: json!({
                    "folder": open.folder, "map": open.map_name, "revision": open.revision,
                    "edits": [{ "line": 2, "insert": [BOX] }],
                }),
            });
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

struct Watched<F> {
    editor: Editor,
    frame: u32,
    at: F,
}

impl<F: FnMut(u32, &mut Editor)> App for Watched<F> {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.editor.start(window)
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.editor.event(window, event)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        if !self.editor.is_loading() {
            (self.at)(self.frame, &mut self.editor);
            self.frame += 1;
        }
        self.editor.frame(window, now)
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

#[test]
fn a_module_adds_a_panel_whose_button_runs_a_command() {
    let name = format!("isotope-panels-{}", std::process::id());
    let folder = Folder(std::env::temp_dir().join(name));
    fs::create_dir(&folder.0).unwrap();
    let mut list = isotope_editor::MODULES.to_vec();
    list.push(&SampleModule);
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
    let has_box = || fs::read_to_string(&map).unwrap().contains(BOX);

    let mut events = Vec::new();
    events.extend(click(10, 596.0, 14.0));
    // The last of the list, after those of the window itself.
    events.extend(click(15, 590.0, 120.0));
    events.extend(click(30, 1120.0, 97.0));
    events.extend(click(50, 1120.0, 131.0));
    // Where people write, Ctrl+Z is not for the map.
    events.extend(click(60, 1120.0, 161.0));
    let key = |key, pressed| Event::Key { key, pressed };
    events.push((65, key(Key::Control, true)));
    events.push((65, key(Key::Letter('Z'), true)));

    let mut pictures = Vec::new();
    let at = |frame, editor: &mut Editor| {
        if [9, 29, 49, 59, 79].contains(&frame) {
            let picture = editor.capture().unwrap().unwrap();
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&picture, &format!("{folder}/panels-{frame}.png"));
            }
            pictures.push(picture);
            assert_eq!(has_box(), frame > 30, "frame {frame}");
        }
    };
    let editor = Editor::open(&mut registry, commands, "game".into(), folder.0.clone());
    let mut watched = Watched {
        editor: editor.unwrap(),
        frame: 0,
        at,
    };
    let platform = Scripted {
        frame_time: Duration::from_millis(100),
        frames: 80,
        events,
        scale: 1.0,
    };
    let options = WindowOptions {
        title: String::new(),
        width: 1280,
        height: 720,
    };
    Box::new(platform).run(options, &mut watched).unwrap();

    let [closed, open, changed, failed, _] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert_eq!(squares(closed), 0);
    assert!(squares(open) > 0);
    assert_eq!(squares(changed), squares(open) + 1);
    assert_eq!(red(changed), 0);
    assert!(red(failed) > 20);
}

fn save(image: &Image, path: &str) {
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&image.rgba).unwrap();
}
