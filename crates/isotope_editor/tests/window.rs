// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens the window without a screen, while others change the map.

mod connection;

use commands::{Call, Command, Commands, Context};
use connection::Connection;
use game_client::loading::Contents;
use game_client::scene::{Scene, camera};
use glam::Vec3;
use isotope_editor::window::Editor;
use modules::{Module, Registry};
use platform_api::{
    App, AppResult, Event, Flow, Key, MouseButton, Platform, Window, WindowOptions,
};
use platform_test::Scripted;
use render_api::{
    Frame, Image, Info, MeshData, MeshId, ModelMeshData, RenderError, Renderer, Renderers, Target,
    TextureData, TextureId,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Duration;
use ui_egui::Egui;

const MAP: &str = "isotope-map 1
ambient 90 90 90
spawn at 2 2 0  facing 90
box min 0 0 -0.2  max 8 8 0  texture ground
box min 0 8 0  max 8 8.2 3  texture wall
light at 4 4 3  color 255 255 255  brightness 1  radius 12
entity door  name hall  move \"0 0 2\"
box min 1 6 0  max 2 6.2 2  texture metal  entity hall
";

/// Of the part that no panel covers.
const MIDDLE: [f32; 2] = [760.0, 360.0];

struct Project {
    workspace: PathBuf,
    commands: Commands,
    context: Context,
    /// How often the window drew.
    drawn: u32,
}

impl Project {
    fn new(test: &str) -> Self {
        let name = format!("isotope-window-{}-{test}", std::process::id());
        let workspace = std::env::temp_dir().join(name);
        fs::create_dir(&workspace).unwrap();
        let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
        let commands = isotope_editor::commands(&mut registry).unwrap();
        let context = isotope_editor::context(workspace.clone());
        let mut project = Self {
            workspace,
            commands,
            context,
            drawn: 0,
        };
        project.run(
            "create-project",
            json!({ "folder": "game", "author": "Ada" }),
        );
        let lines: Vec<_> = MAP.lines().collect();
        project.run(
            "create-map",
            json!({ "folder": "game", "map": "maps/test.map", "lines": lines }),
        );
        let settings = project.workspace.join("game/isotope.toml");
        let text = fs::read_to_string(&settings).unwrap();
        let text = text.replace("maps/start.map", "maps/test.map");
        fs::write(settings, text).unwrap();
        project
    }

    fn run(&mut self, command: &str, input: Value) -> Value {
        let call = Call {
            command,
            input,
            confirmed: false,
        };
        self.commands.run(&mut self.context, call).unwrap()
    }

    fn map(&self) -> String {
        fs::read_to_string(self.workspace.join("game/maps/test.map")).unwrap()
    }

    fn write_map(&self, text: &str) {
        fs::write(self.workspace.join("game/maps/test.map"), text).unwrap();
    }

    /// As an agent would, from outside the window.
    fn add(&mut self, line: &str) {
        let map = json!({ "folder": "game", "map": "maps/test.map" });
        let read = self.run("read-map", map);
        let end = read["line_count"].as_u64().unwrap() + 1;
        self.run(
            "edit-map",
            json!({
                "folder": "game", "map": "maps/test.map", "revision": read["revision"],
                "edits": [{ "line": end, "insert": [line] }],
            }),
        );
    }

    /// Ten frames for each second. `at` runs before each frame.
    fn open(
        &mut self,
        frames: u32,
        events: Vec<(u32, Event)>,
        at: impl FnMut(&mut Project, u32, &mut Editor),
    ) {
        self.open_with(Some("game"), frames, events, at);
    }

    fn open_with(
        &mut self,
        project: Option<&str>,
        frames: u32,
        events: Vec<(u32, Event)>,
        at: impl FnMut(&mut Project, u32, &mut Editor),
    ) {
        let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
        let commands = isotope_editor::commands(&mut registry).unwrap();
        let workspace = self.workspace.clone();
        let project = project.map(String::from);
        let editor = Editor::open(&mut registry, commands, project, workspace).unwrap();
        let mut watched = Watched {
            editor,
            frame: 0,
            has_news: false,
            project: self,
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
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.workspace);
    }
}

/// Draws only when a real window would.
struct Watched<'a, F> {
    editor: Editor,
    frame: u32,
    has_news: bool,
    project: &'a mut Project,
    at: F,
}

impl<F: FnMut(&mut Project, u32, &mut Editor)> App for Watched<'_, F> {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.editor.start(window)
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.has_news = true;
        self.editor.event(window, event)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        if !self.editor.is_loading() {
            (self.at)(self.project, self.frame, &mut self.editor);
            self.frame += 1;
        }
        let must_draw = self.editor.rest(now)?.is_zero();
        if std::mem::take(&mut self.has_news) || must_draw {
            self.project.drawn += 1;
            return self.editor.frame(window, now);
        }
        Ok(Flow::Continue)
    }

    fn is_loading(&self) -> bool {
        self.editor.is_loading()
    }
}

fn picture(editor: &mut Editor) -> Image {
    editor.capture().unwrap().unwrap()
}

/// Says where two pictures differ, without all of their pixels.
fn assert_same(a: &Image, b: &Image) {
    assert_same_from(0, a, b);
}

/// The same below a row.
fn assert_same_from(top: usize, a: &Image, b: &Image) {
    /// Nobody can see it. The renderer once drew single pixels of the same text with
    /// a difference of 1, depending on which letters had been needed first.
    const INVISIBLE: u8 = 2;
    let far = |(a, b): (&[u8], &[u8])| {
        let channels = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
        channels.max().unwrap_or_default()
    };
    let width = a.width as usize;
    let pixels = a.rgba.chunks(4).zip(b.rgba.chunks(4)).map(far).enumerate();
    let other = pixels.skip(top * width).filter(|(_, far)| *far > INVISIBLE);
    let other: Vec<_> = other.map(|(i, far)| (i % width, i / width, far)).collect();
    let (x, y) = (other.iter().map(|at| at.0), other.iter().map(|at| at.1));
    assert!(
        other.is_empty(),
        "{} pixels differ, by up to {:?}, x {:?} to {:?}, y {:?} to {:?}",
        other.len(),
        other.iter().map(|at| at.2).max(),
        x.clone().min(),
        x.max(),
        y.clone().min(),
        y.max()
    );
}

/// Of the part that shows the map: how many pixels differ.
fn difference(a: &Image, b: &Image) -> usize {
    let mut count = 0;
    for y in 60..600 {
        for x in 300..1280 {
            let i = (y * a.width as usize + x) * 4;
            let far = |c: usize| a.rgba[i + c].abs_diff(b.rgba[i + c]) > 12;
            count += usize::from((0..3).any(far));
        }
    }
    count
}

fn click(at: u32, x: f32, y: f32, button: MouseButton) -> Vec<(u32, Event)> {
    let press = |pressed| Event::MouseButton { button, pressed };
    vec![
        (at, Event::PointerMoved { x, y }),
        (at + 1, press(true)),
        (at + 2, press(false)),
    ]
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key { key, pressed }
}

#[test]
fn a_change_from_outside_appears_and_can_be_taken_back() {
    let mut project = Project::new("change");
    // The button at the top left, and then the keys.
    let mut events = click(30, 30.0, 14.0, MouseButton::Left);
    events.extend([
        // On a German keyboard, where Y and Z are in each other's place.
        (50, key(Key::Control, true)),
        (50, key(Key::Letter('Z'), true)),
        (50, Event::Shortcut('Y')),
        (51, key(Key::Letter('Z'), false)),
        (51, key(Key::Control, false)),
        (70, key(Key::Control, true)),
        (70, key(Key::Letter('Y'), true)),
        (70, Event::Shortcut('Z')),
    ]);
    let mut pictures = Vec::new();
    project.open(91, events, |project, frame, editor| {
        if frame == 10 {
            project.add("box min 3 5 0  max 5 6 2  texture crate");
        }
        if [9, 29, 49, 69, 90].contains(&frame) {
            pictures.push(picture(editor));
            let has_box = project.map().contains("texture crate");
            assert_eq!(has_box, [29, 69].contains(&frame), "frame {frame}");
        }
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, image) in pictures.iter().enumerate() {
            save(image, &format!("{folder}/window-{i}.png"));
        }
    }
    let [before, with, without, again, end] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert!(difference(before, with) > 5000);
    assert!(difference(before, without) < 200);
    assert!(difference(with, again) < 200);
    assert!(difference(before, end) < 200);
}

#[test]
fn shift_still_counts_after_looking_around() {
    let mut project = Project::new("shift");
    project.add("box min 3 5 0  max 5 6 2  texture crate");
    let right = |pressed| Event::MouseButton {
        button: MouseButton::Right,
        pressed,
    };
    let [x, y] = MIDDLE;
    let events = vec![
        (10, key(Key::Control, true)),
        (10, Event::Shortcut('Z')),
        (11, key(Key::Control, false)),
        (20, Event::PointerMoved { x, y }),
        (20, right(true)),
        (21, key(Key::Shift, true)),
        (22, right(false)),
        (30, key(Key::Control, true)),
        (30, Event::Shortcut('Z')),
    ];
    project.open(40, events, |project, frame, _| {
        let has_box = project.map().contains("texture crate");
        assert_eq!(has_box, !(10..30).contains(&frame), "frame {frame}");
    });
}

/// Plays the map with `program` in frame 20, waits for the end, and then lets an
/// agent and Ctrl+Z change the map. Returns what the window says after the game.
fn try_out(project: &mut Project, program: &str, start: Vec<(u32, Event)>) -> String {
    let before = project.map();
    let mut events = start;
    events.extend([
        (60, key(Key::Control, true)),
        (60, Event::Shortcut('Z')),
        (61, key(Key::Control, false)),
    ]);
    let mut said = None;
    project.open(70, events, |project, frame, editor| {
        match frame {
            0 => editor.play_with(program.into()),
            20 => assert!(!editor.is_playing()),
            // It may be over already. The time of this window stands still, but not that
            // of the game. Each of these frames looks again, for slower computers.
            25..45 if editor.is_playing() => std::thread::sleep(Duration::from_secs(1)),
            45 => {
                assert!(!editor.is_playing());
                said = editor.refused().map(String::from);
                assert_eq!(project.map(), before);
                project.write_map(MAP);
            }
            50 => project.add("box min 3 5 0  max 5 6 2  texture crate"),
            55 | 69 => {
                let has_box = project.map().contains("texture crate");
                assert_eq!(has_box, frame == 55, "frame {frame}");
            }
            _ => {}
        }
    });
    said.unwrap()
}

/// Its end is not one that the game had planned.
#[test]
fn a_game_that_crashes_leaves_the_editor_working() {
    let mut project = Project::new("crash");
    // This program knows nothing of what it is asked, so it panics.
    let program = std::env::current_exe().unwrap();
    let button = click(20, 1105.0, 14.0, MouseButton::Left);
    let said = try_out(&mut project, program.to_str().unwrap(), button);
    assert!(
        said.starts_with("The game ended with an error: exit"),
        "{said}"
    );
}

#[test]
fn a_game_that_cannot_start_says_why() {
    let mut project = Project::new("play");
    project.write_map(&MAP.replace("light", "lamp"));
    let start = vec![(22, key(Key::Function(5), true))];
    let said = try_out(&mut project, env!("CARGO_BIN_EXE_isotope-editor"), start);
    let expected = "The game ended with an error: maps/test.map, line 6: unknown statement";
    assert!(said.starts_with(expected), "{said}");
}

#[test]
fn the_menu_beside_play_keeps_the_choice() {
    let mut project = Project::new("players");
    // What it says gets longer, and everything in it moves to the left.
    let mut events = click(10, 1044.0, 14.0, MouseButton::Left);
    events.extend(click(15, 1063.0, 63.0, MouseButton::Left));
    events.extend(click(20, 1130.0, 109.0, MouseButton::Left));
    // Closes the menu, and the game can't start.
    events.extend(click(30, 760.0, 360.0, MouseButton::Left));
    events.extend(press(35, Key::Function(5)));
    let mut said = Vec::new();
    project.open(40, events, |_, frame, editor| {
        editor.play_with("no-such-program".into());
        if [9, 19, 29, 39].contains(&frame) {
            said.push(editor.plays_with());
        }
    });
    let chosen = "3 players, 100 ms";
    assert_eq!(said, ["1 player", "3 players", chosen, chosen]);
}

#[test]
fn a_program_that_is_gone_is_named() {
    let mut project = Project::new("gone");
    let start = vec![(20, key(Key::Function(5), true))];
    project.open(23, start, |_, frame, editor| match frame {
        0 => editor.play_with("no-such-program".into()),
        22 => {
            assert!(!editor.is_playing());
            assert!(editor.refused().unwrap().contains("can't start"));
        }
        _ => {}
    });
}

#[test]
fn a_window_rests_while_nothing_changes() {
    let mut project = Project::new("rest");
    let right = |pressed| Event::MouseButton {
        button: MouseButton::Right,
        pressed,
    };
    let [x, y] = MIDDLE;
    let events = vec![
        (100, Event::PointerMoved { x, y }),
        (100, right(true)),
        (110, right(false)),
    ];
    let mut drawn = Vec::new();
    let mut pictures = Vec::new();
    project.open(200, events, |project, frame, editor| {
        drawn.push(project.drawn);
        match frame {
            // Half a second later, it is there.
            49 | 55 => pictures.push(picture(editor)),
            50 => project.add("box min 3 5 0  max 5 6 2  texture crate"),
            150 => project.add("water min 0 0 0  max 8 8 0.5  texture ground"),
            _ => {}
        }
    });
    let between = |from: usize, to: usize| drawn[to] - drawn[from];
    assert!(between(0, 20) > 1);
    assert_eq!(between(20, 50), 0);
    assert!(difference(&pictures[0], &pictures[1]) > 5000);
    assert_eq!(between(70, 100), 0);
    // Someone looks around, and then sees water that moves.
    assert!(between(100, 110) >= 10);
    assert_eq!(between(120, 150), 0);
    assert!(between(160, 199) >= 39, "{}", between(160, 199));
}

#[test]
fn a_file_that_is_gone_for_a_moment_changes_nothing() {
    let mut project = Project::new("moment");
    let map = project.workspace.join("game/maps/test.map");
    let away = project.workspace.join("away");
    let mut pictures = Vec::new();
    project.open(50, Vec::new(), |project, frame, editor| {
        match frame {
            // The window looks at every third frame, and must meet one of these.
            10 | 20 | 30 => {
                pictures.push((project.drawn, picture(editor)));
                fs::rename(&map, &away).unwrap();
            }
            11 | 21 | 31 => fs::rename(&away, &map).unwrap(),
            // Now it stays away.
            40 => fs::rename(&map, &away).unwrap(),
            _ => {}
        }
        if [19, 29, 39, 49].contains(&frame) {
            pictures.push((project.drawn, picture(editor)));
        }
    });
    let (drawn, before) = &pictures[0];
    for (later, picture) in &pictures[1..6] {
        assert_eq!(later, drawn);
        assert!(picture.rgba == before.rgba);
    }
    let gone = &pictures[6].1;
    assert!(gone.rgba != before.rgba);
}

#[test]
fn a_new_map_is_listed_while_the_open_one_is_missing() {
    let mut project = Project::new("listed");
    let settings = project.workspace.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    // The project itself can't be opened without its start map.
    fs::write(settings, text.replace("maps/test.map", "maps/start.map")).unwrap();
    let map = project.workspace.join("game/maps/test.map");
    let mut pictures = Vec::new();
    let events = click(5, 60.0, 121.0, MouseButton::Left);
    project.open(40, events, |project, frame, editor| {
        match frame {
            10 => fs::rename(&map, project.workspace.join("away")).unwrap(),
            20 => fs::write(map.with_file_name("other.map"), MAP).unwrap(),
            _ => {}
        }
        if [19, 39].contains(&frame) {
            pictures.push(picture(editor));
        }
    });
    let list = [0, 56, 230, 150];
    let white = |image| count(image, list, [140, 140, 140]);
    assert!(white(&pictures[1]) > white(&pictures[0]));
}

#[test]
fn a_window_draws_even_if_there_is_nothing_to_list() {
    let mut project = Project::new("nothing");
    fs::remove_dir_all(project.workspace.join("game")).unwrap();
    project.open_with(None, 5, Vec::new(), |_, _, _| {});
    assert!(project.drawn > 0);
}

#[test]
fn a_broken_map_leaves_the_last_good_one_in_view() {
    let mut project = Project::new("broken");
    let mut pictures = Vec::new();
    project.open(60, Vec::new(), |project, frame, editor| {
        let file = project.workspace.join("game/maps/test.map");
        match frame {
            9 | 29 | 59 => pictures.push(picture(editor)),
            10 => fs::write(file, format!("{MAP}bax min 0 0 0\n")).unwrap(),
            30 => fs::write(file, MAP).unwrap(),
            _ => {}
        }
    });
    let [before, broken, repaired] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert!(difference(before, broken) < 200);
    // The panel at the bottom grows by the message.
    assert_ne!(before.rgba, broken.rgba);
    assert_same(before, repaired);
}

#[test]
fn the_right_button_looks_around_and_keys_fly() {
    let mut project = Project::new("fly");
    let [x, y] = MIDDLE;
    let right = |pressed| Event::MouseButton {
        button: MouseButton::Right,
        pressed,
    };
    let events = vec![
        // Without the button, neither does anything.
        (10, Event::MouseMoved { dx: 300.0, dy: 0.0 }),
        (10, key(Key::Letter('W'), true)),
        (15, key(Key::Letter('W'), false)),
        (20, Event::PointerMoved { x, y }),
        (21, right(true)),
        (21, Event::MouseMoved { dx: 300.0, dy: 0.0 }),
        (22, right(false)),
        (31, right(true)),
        (31, key(Key::Letter('W'), true)),
        (35, right(false)),
        (50, right(true)),
        (51, right(false)),
    ];
    let mut pictures = Vec::new();
    project.open(60, events, |_, frame, editor| {
        if [9, 19, 29, 39, 59].contains(&frame) {
            pictures.push(picture(editor));
        }
    });
    let [start, same, turned, flown, end] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert_eq!(difference(start, same), 0);
    assert!(difference(same, turned) > 5000);
    assert!(difference(turned, flown) > 5000);
    // The key was released with the mouse, as far as the camera knows.
    assert_eq!(difference(flown, end), 0);
}

#[test]
fn a_new_window_opens_where_the_last_one_was() {
    let mut project = Project::new("again");
    let lines: Vec<_> = MAP.lines().collect();
    let other = json!({ "folder": "game", "map": "maps/other.map", "lines": lines });
    project.run("create-map", other);
    let [x, y] = MIDDLE;
    let right = |pressed| Event::MouseButton {
        button: MouseButton::Right,
        pressed,
    };
    // The first map in the list, which is not the start map.
    let mut events = click(5, 60.0, 95.0, MouseButton::Left);
    events.extend([
        (20, Event::PointerMoved { x, y }),
        (21, right(true)),
        (21, Event::MouseMoved { dx: 300.0, dy: 9.0 }),
        (21, key(Key::Letter('W'), true)),
        (25, right(false)),
    ]);
    let mut pictures = Vec::new();
    // Nothing tells the window that it ends, as if it was stopped.
    project.open(40, events, |_, frame, editor| {
        if [4, 39].contains(&frame) {
            pictures.push(picture(editor));
        }
    });
    let file = project.workspace.join("game/.isotope/last-view.toml");
    let kept = fs::read_to_string(&file).unwrap();
    assert!(kept.contains("\"maps/other.map\""), "{kept}");

    let mut reopen = |text: &str| {
        fs::write(&file, text).unwrap();
        let mut again = None;
        project.open(10, Vec::new(), |_, frame, editor| {
            if frame == 9 {
                again = Some(picture(editor));
            }
        });
        again.unwrap()
    };
    let [start, left] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert!(difference(start, left) > 5000);
    assert_eq!(difference(&reopen(&kept), left), 0);
    let gone = kept.replace("other", "gone");
    assert_eq!(difference(&reopen(&gone), start), 0);
    assert_eq!(difference(&reopen(&kept[..kept.len() / 2]), start), 0);
}

#[test]
fn panels_stay_where_they_were_put() {
    let mut project = Project::new("layout");
    let left = |pressed| Event::MouseButton {
        button: MouseButton::Left,
        pressed,
    };
    let at = |x, y| Event::PointerMoved { x, y };
    // The list of entities goes to the right of the map.
    let events = vec![
        (10, at(30.0, 190.0)),
        (11, left(true)),
        (12, at(300.0, 300.0)),
        (13, at(1010.0, 370.0)),
        (14, left(false)),
        (15, at(700.0, 500.0)),
    ];
    let mut pictures = Vec::new();
    project.open(30, events, |_, frame, editor| {
        if [9, 29].contains(&frame) {
            pictures.push(picture(editor));
        }
    });
    let file = project.workspace.join("game/.isotope/window-layout.toml");
    let kept = fs::read_to_string(&file).unwrap();

    let mut reopen = |text: &str, events, name: &str| {
        fs::write(&file, text).unwrap();
        let mut again = None;
        project.open(30, events, |_, frame, editor| {
            if frame == 29 {
                again = Some(picture(editor));
            }
        });
        let again = again.unwrap();
        if let Ok(folder) = std::env::var("PICTURES") {
            save(&again, &format!("{folder}/layout-{name}.png"));
        }
        again
    };
    let [start, moved] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert!(difference(start, moved) > 5000);
    assert_same(&reopen(&kept, Vec::new(), "again"), moved);
    let half = &kept[..kept.len() / 2];
    assert_same(&reopen(half, Vec::new(), "damaged"), start);
    let two_maps = "closed = []\nwindow = { row = [{ size = 1, part = \"map\" }, \
                    { size = 1, part = \"map\" }] }\n";
    assert_same(&reopen(two_maps, Vec::new(), "two-maps"), start);

    let mut reset = click(5, 596.0, 14.0, MouseButton::Left);
    reset.extend(click(10, 600.0, 154.0, MouseButton::Left));
    // Away from everything that lights up.
    reset.push((20, at(700.0, 500.0)));
    assert_same(&reopen(&kept, reset, "reset"), start);

    // The 2D views are as they were too, also after they are switched off.
    let views = |at| click(at, 1262.0, 14.0, MouseButton::Left);
    let mut on = views(5);
    on.push((10, at(700.0, 500.0)));
    let four = reopen("", on, "views");
    let kept_on = fs::read_to_string(&file).unwrap();
    // The one from above fits into its place at first, which the warnings make smaller.
    let again = reopen(&kept_on, Vec::new(), "views-again");
    assert!(difference(&again, start) > 5000);
    assert_same_from(370, &again, &four);
    let mut off = views(5);
    off.push((10, at(700.0, 500.0)));
    assert_same(&reopen(&kept_on, off, "views-off"), start);
    let kept_off = fs::read_to_string(&file).unwrap();
    assert_same(&reopen(&kept_off, Vec::new(), "views-off-again"), start);

    // Closed with its cross, and opened with the menu again.
    let mut close = click(5, 51.0, 66.0, MouseButton::Left);
    close.push((10, at(700.0, 500.0)));
    let closed = reopen("", close.clone(), "closed");
    assert!(closed.rgba != start.rgba);
    close.extend(click(11, 596.0, 14.0, MouseButton::Left));
    close.extend(click(14, 590.0, 42.0, MouseButton::Left));
    close.extend(click(18, 700.0, 500.0, MouseButton::Left));
    assert_same(&reopen("", close, "opened"), start);
}

#[test]
fn a_project_that_nothing_can_be_written_to_is_still_shown() {
    let mut project = Project::new("read-only");
    let private = project.workspace.join("game/.isotope");
    let _ = fs::remove_dir_all(&private);
    // As good as no permission, which would not stop an administrator.
    fs::write(private, "").unwrap();
    let mut seen = None;
    project.open(10, Vec::new(), |_, frame, editor| {
        if frame == 9 {
            seen = Some(picture(editor));
        }
    });
    // Textures that are missing, on the floor and the wall.
    let pink = count(&seen.unwrap(), [300, 60, 1280, 600], [160, 0, 160]);
    assert!(pink > 5000, "{pink}");
}

#[test]
fn a_window_that_closes_at_once_keeps_the_last_change() {
    let mut project = Project::new("closes");
    let button = |button, pressed| Event::MouseButton { button, pressed };
    let at = |[x, y]: [f32; 2]| Event::PointerMoved { x, y };
    let events = vec![
        (10, at([30.0, 190.0])),
        (11, button(MouseButton::Left, true)),
        (12, at([300.0, 300.0])),
        (13, at([1010.0, 370.0])),
        (14, button(MouseButton::Left, false)),
        (15, at(MIDDLE)),
        (15, button(MouseButton::Right, true)),
        (15, Event::MouseMoved { dx: 300.0, dy: 0.0 }),
        (15, Event::CloseRequested),
    ];
    let mut start = String::new();
    let folder = project.workspace.join("game/.isotope");
    let read = |file: &str| fs::read_to_string(folder.join(file));
    project.open(30, events, |_, frame, _| {
        assert!(frame < 16);
        if frame == 9 {
            start = read("last-view.toml").unwrap();
        }
    });
    let layout = read("window-layout.toml").expect("the panel that moved");
    let (left, _) = layout.split_once("\"map\"").unwrap();
    assert!(!left.contains("Entities"), "{layout}");
    assert_ne!(read("last-view.toml").unwrap(), start);
}

#[test]
fn projects_are_made_and_opened_from_the_window() {
    let mut project = Project::new("projects");
    let left = |at, [x, y]: [f32; 2]| click(at, x, y, MouseButton::Left);
    let write = |at, text: &'static str| text.chars().map(move |c| (at, Event::Typed(c)));
    const MENU: [f32; 2] = [1160.0, 14.0];
    let mut events = left(5, MENU);
    events.extend(left(12, [1000.0, 97.0]));
    events.extend(write(16, "new"));
    // Without an author, it is refused, and the menu still has the folder.
    let create = [927.0, 145.0];
    events.extend(left(20, create));
    events.extend(left(25, MENU));
    events.extend(left(30, [1000.0, 121.0]));
    events.extend(write(34, "Ada"));
    events.extend(left(36, create));
    // Back to the first one.
    events.extend(left(60, MENU));
    events.extend(left(65, [1000.0, 42.0]));
    events.push((70, Event::PointerMoved { x: 700.0, y: 500.0 }));
    let new = project.workspace.join("new");
    let mut pictures = Vec::new();
    project.open(90, events, |_, frame, editor| {
        if [4, 11, 24, 35, 59, 64, 89].contains(&frame) {
            pictures.push(picture(editor));
        }
        assert_eq!(new.join("isotope.toml").exists(), frame > 38, "{frame}");
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, image) in pictures.iter().enumerate() {
            save(image, &format!("{folder}/projects-{i}.png"));
        }
    }
    assert!(difference(&pictures[0], &pictures[4]) > 5000);
    let bottom = [0, 640, 1280, 720];
    assert!(count(&pictures[2], bottom, [255, 0, 0]) > 20);
    assert_eq!(count(&pictures[4], bottom, [255, 0, 0]), 0);
    assert_eq!(difference(&pictures[0], &pictures[6]), 0);
    // What the window keeps belongs to the project that was open.
    let view = |folder: &str| {
        let file = project
            .workspace
            .join(folder)
            .join(".isotope/last-view.toml");
        fs::read_to_string(file).unwrap()
    };
    assert!(view("new").contains("maps/start.map"));
    assert!(view("game").contains("maps/test.map"));
}

#[test]
fn a_window_without_a_project_lists_them_and_makes_one() {
    let mut project = Project::new("none");
    let left = |at, [x, y]: [f32; 2]| click(at, x, y, MouseButton::Left);
    let write = |at, text: &'static str| text.chars().map(move |c| (at, Event::Typed(c)));
    const CREATE: [f32; 2] = [35.0, 184.0];
    // Keys for a map do nothing yet.
    let mut events = vec![
        (3, key(Key::Control, true)),
        (3, Event::Shortcut('Z')),
        (4, key(Key::Control, false)),
    ];
    // Without a name, it is refused.
    events.extend(left(10, CREATE));
    events.extend(left(20, [100.0, 132.0]));
    events.extend(write(24, "new"));
    events.extend(left(26, [100.0, 158.0]));
    events.extend(write(30, "Ada"));
    events.extend(left(32, CREATE));
    let new = project.workspace.join("new");
    let mut pictures = Vec::new();
    project.open_with(None, 60, events, |project, frame, editor| {
        if [2, 9, 19, 31, 59].contains(&frame) {
            pictures.push(picture(editor));
        }
        if frame == 5 {
            let other = json!({ "folder": "other", "author": "Ada" });
            project.run("create-project", other);
        }
        assert_eq!(new.join("isotope.toml").exists(), frame > 34, "{frame}");
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, image) in pictures.iter().enumerate() {
            save(image, &format!("{folder}/none-{i}.png"));
        }
    }
    let bottom = [0, 640, 1280, 720];
    let errors = |i: usize| count(&pictures[i], bottom, [255, 0, 0]);
    assert_eq!((errors(1), errors(4)), (0, 0));
    assert!(errors(2) > 20);
    assert_ne!(
        pictures[0].rgba, pictures[1].rgba,
        "a project that someone made"
    );
    let kept = |folder: &str| {
        project
            .workspace
            .join(folder)
            .join(".isotope/last-view.toml")
    };
    assert!(kept("new").exists() && !kept("game").exists());

    // A click opens one that is there.
    let mut seen = Vec::new();
    project.open_with(None, 40, left(10, [30.0, 48.0]), |_, frame, editor| {
        if [9, 39].contains(&frame) {
            seen.push(picture(editor));
        }
    });
    assert!(difference(&seen[0], &seen[1]) > 5000);
    assert!(
        project
            .workspace
            .join("game/.isotope/last-view.toml")
            .exists()
    );
}

#[test]
fn a_tiny_window_with_every_view_still_works() {
    let mut project = Project::new("tiny");
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    for (i, [width, height]) in [[1, 1], [40, 720], [1280, 30], [1280, 720]]
        .into_iter()
        .enumerate()
    {
        events.push((10 + 3 * i as u32, Event::Resized { width, height }));
    }
    let mut pictures = Vec::new();
    project.open(30, events, |_, frame, editor| {
        if [9, 29].contains(&frame) {
            pictures.push(picture(editor));
        }
    });
    assert_eq!(difference(&pictures[0], &pictures[1]), 0);
}

/// How many pixels of a part of the picture have about this color.
fn count(image: &Image, [left, top, right, bottom]: [usize; 4], color: [u8; 3]) -> usize {
    let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
    let is_near = |&(x, y): &(usize, usize)| {
        let i = (y * image.width as usize + x) * 4;
        (0..3).all(|c| image.rgba[i + c].abs_diff(color[c]) < 30)
    };
    places.filter(is_near).count()
}

#[test]
fn the_map_appears_from_three_more_sides() {
    const ABOVE: [usize; 4] = [770, 60, 1270, 350];
    const FRONT: [usize; 4] = [250, 390, 750, 660];
    const RIGHT: [usize; 4] = [770, 390, 1270, 660];
    const WORLD: [u8; 3] = [158, 162, 170];
    const ENTITY: [u8; 3] = [80, 170, 255];
    const SELECTED: [u8; 3] = [255, 135, 50];
    /// In the view from above.
    const DOOR: [f32; 2] = [930.0, 139.0];
    let mut project = Project::new("views");
    project.add("entity stop  name far  origin \"7 4 1\"");
    let mut events = click(10, 1262.0, 14.0, MouseButton::Left);
    events.extend(click(20, DOOR[0], DOOR[1], MouseButton::Left));
    // The wheel, and then a pull.
    events.push((40, Event::Scrolled { dx: 0.0, dy: 200.0 }));
    events.push((
        60,
        Event::MouseButton {
            button: MouseButton::Left,
            pressed: true,
        },
    ));
    events.push((
        61,
        Event::PointerMoved {
            x: DOOR[0] + 60.0,
            y: DOOR[1] + 50.0,
        },
    ));
    events.push((
        62,
        Event::MouseButton {
            button: MouseButton::Left,
            pressed: false,
        },
    ));
    events.extend(click(70, 1262.0, 14.0, MouseButton::Left));
    let mut pictures = Vec::new();
    project.open(81, events, |_, frame, editor| {
        if [9, 19, 39, 59, 69, 80].contains(&frame) {
            pictures.push(picture(editor));
        }
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, image) in pictures.iter().enumerate() {
            save(image, &format!("{folder}/views-{i}.png"));
        }
    }
    let [alone, four, selected, zoomed, pulled, end] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    for view in [ABOVE, FRONT, RIGHT] {
        assert_eq!(count(alone, view, ENTITY), 0);
        assert!(count(four, view, WORLD) > 300);
        assert!(count(four, view, ENTITY) > 50);
        assert_eq!(count(four, view, SELECTED), 0);
        assert!(count(selected, view, SELECTED) > 50);
    }
    // Only the view with the pointer moves.
    assert!(count(zoomed, ABOVE, SELECTED) > count(selected, ABOVE, SELECTED) * 3 / 2);
    assert_eq!(
        count(zoomed, FRONT, SELECTED),
        count(selected, FRONT, SELECTED)
    );
    let before = [770, 60, 1270, 162];
    assert!(count(zoomed, before, SELECTED) > 50);
    assert_eq!(count(pulled, before, SELECTED), 0);
    assert!(count(pulled, ABOVE, SELECTED) > 50);
    // The click also moved the camera, as one in the list does.
    assert!(difference(alone, end) > 5000);
    assert_eq!(count(end, FRONT, SELECTED), 0);
}

/// In the window with 2D views.
const TWO_D: [f32; 2] = [1262.0, 14.0];
const PLACE: [f32; 2] = [287.0, 40.0];
/// What the tool places.
const WHAT: [f32; 2] = [347.0, 40.0];
const SEARCH: [f32; 2] = [377.0, 70.0];
/// The only one that was found.
const FOUND: [f32; 2] = [377.0, 97.0];

fn choose(at: u32, search: &'static str) -> Vec<(u32, Event)> {
    let mut events = click(at, WHAT[0], WHAT[1], MouseButton::Left);
    events.extend(click(at + 4, SEARCH[0], SEARCH[1], MouseButton::Left));
    events.extend(search.chars().map(|c| (at + 8, Event::Typed(c))));
    events.extend(click(at + 10, FOUND[0], FOUND[1], MouseButton::Left));
    events
}

fn save_all(pictures: &[Image], name: &str) {
    if let Ok(folder) = std::env::var("PICTURES") {
        for (i, image) in pictures.iter().enumerate() {
            save(image, &format!("{folder}/{name}-{i}.png"));
        }
    }
}

#[test]
fn a_click_places_what_was_chosen_from_the_list() {
    let mut project = Project::new("place");
    let left = |at, [x, y]: [f32; 2]| click(at, x, y, MouseButton::Left);
    // On the floor in 3D, a light first.
    let floor = [800.0, 620.0];
    let mut events = left(5, PLACE);
    events.extend(left(10, floor));
    events.extend(choose(20, "enters"));
    events.extend(left(40, floor));
    // From above.
    events.extend(left(50, TWO_D));
    events.extend(left(60, [1052.0, 244.0]));
    // Put away again, the mouse places nothing.
    events.extend(left(70, PLACE));
    events.extend(left(75, [1052.0, 270.0]));
    let mut pictures = Vec::new();
    let mut added = Vec::new();
    project.open(90, events, |project, frame, editor| {
        if [9, 19, 28, 39, 49, 69, 89].contains(&frame) {
            pictures.push(picture(editor));
            let map = project.map();
            let new = map.lines().filter(|line| !MAP.contains(line));
            added.push(new.map(String::from).collect::<Vec<_>>());
        }
    });
    save_all(&pictures, "place");
    let counts: Vec<_> = added.iter().map(Vec::len).collect();
    assert_eq!(counts, [0, 1, 1, 1, 2, 3, 3], "{added:?}");
    let all = &added[6];
    let start = |line: &str, start: &str| assert!(line.starts_with(start), "{line}");
    let find = |text: &str| all.iter().find(|line| line.contains(text)).unwrap();
    assert!(
        find("light at").contains(" 0.25  color 255 255 255  "),
        "{all:?}"
    );
    start(find("trigger-1"), "entity trigger  name trigger-1  min \"");
    // As high as the last one, which was on the floor.
    let second = find("trigger-2");
    let corner = |name: &str| -> Vec<f32> {
        let (_, rest) = second.split_once(&format!("{name} \"")).unwrap();
        let (corner, _) = rest.split_once('"').unwrap();
        corner.split(' ').map(|n| n.parse().unwrap()).collect()
    };
    assert_eq!((corner("min")[2], corner("max")[2]), (0.0, 1.0));
    // It appears where the pointer was, with the others of its kind.
    const ENTITY: [u8; 3] = [80, 170, 255];
    assert!(count(&pictures[5], [1030, 225, 1075, 265], ENTITY) > 50);
}

#[test]
fn links_are_lines_and_a_broken_one_leads_to_its_entity() {
    const ABOVE: [usize; 4] = [770, 60, 1270, 350];
    const IN_3D: [usize; 4] = [240, 60, 750, 350];
    const SELECTED: [u8; 3] = [255, 135, 50];
    let mut project = Project::new("links");
    let left = |at, [x, y]: [f32; 2]| click(at, x, y, MouseButton::Left);
    project.add("entity trigger  target \"hall nobody\"  min \"4 4 0\"  max \"5 5 1\"");
    let mut events = left(5, TWO_D);
    // In the list of problems.
    events.extend(left(20, [100.0, 333.0]));
    events.push((25, Event::PointerMoved { x: 700.0, y: 690.0 }));
    let mut pictures = Vec::new();
    project.open(80, events, |project, frame, editor| {
        if [19, 39, 79].contains(&frame) {
            pictures.push(picture(editor));
        }
        if frame == 40 {
            let map = project.workspace.join("game/maps/test.map");
            let text = project.map().replace("hall nobody", "hall");
            fs::write(map, text).unwrap();
        }
    });
    save_all(&pictures, "links");
    let [start, selected, repaired] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    for view in [ABOVE, IN_3D] {
        assert_eq!(count(start, view, SELECTED), 0);
    }
    // The outline of the trigger and the line to the door.
    assert!(count(selected, ABOVE, SELECTED) > 200);
    assert!(count(selected, IN_3D, SELECTED) > 50);
    // The end of the line, away from the trigger, is blue before.
    let way = [940, 145, 1000, 190];
    let is_blue = |p: &&[u8; 4]| p[2] > 90 && p[2] > p[0] + 50;
    let blue = |image: &Image| {
        let rows = way[1]..way[3];
        let rows = rows.map(|y| &image.rgba[(y * 1280 + way[0]) * 4..(y * 1280 + way[2]) * 4]);
        rows.flat_map(|row| row.as_chunks::<4>().0)
            .filter(is_blue)
            .count()
    };
    assert!(blue(start) > 20, "{}", blue(start));
    let problems = [0, 290, 230, 360];
    let white = |image| count(image, problems, [200, 200, 200]);
    assert!(white(start) > 50);
    assert_eq!(white(repaired), 0);
}

#[test]
fn a_new_type_of_a_script_can_be_placed_at_once() {
    let mut project = Project::new("script");
    let left = |at, [x, y]: [f32; 2]| click(at, x, y, MouseButton::Left);
    let mut events = left(5, PLACE);
    events.extend(choose(30, "beacon"));
    events.extend(left(50, [600.0, 560.0]));
    let scripts = project.workspace.join("game/scripts");
    project.open(70, events, |project, frame, _| {
        if frame == 15 {
            fs::create_dir_all(&scripts).unwrap();
            let script = "entity_type('beacon', 'Shines far')\n\
                          property('origin', vector.create(0, 0, 0), 'Where it is')\n";
            fs::write(scripts.join("beacon.luau"), script).unwrap();
        }
        let is_there = project
            .map()
            .contains("entity beacon  name beacon-1  origin \"");
        assert_eq!(is_there, frame > 51, "{frame}");
    });
}

#[test]
fn agents_can_only_connect_while_the_box_is_ticked() {
    let mut project = Project::new("agents");
    let mut events = click(10, 282.0, 14.0, MouseButton::Left);
    events.extend(click(30, 282.0, 14.0, MouseButton::Left));
    events.push((40, Event::PointerMoved { x: 700.0, y: 300.0 }));
    events.push((5, Event::PointerMoved { x: 700.0, y: 300.0 }));
    events.push((20, Event::PointerMoved { x: 700.0, y: 300.0 }));
    let mut pictures = Vec::new();
    project.open(60, events, |_, frame, editor| {
        match frame {
            // It starts in a thread of its own, by the clock of the wall.
            22 => std::thread::sleep(Duration::from_secs(1)),
            9 | 29 | 59 => pictures.push(picture(editor)),
            _ => {}
        }
    });
    if let Ok(folder) = std::env::var("PICTURES") {
        save(&pictures[1], &format!("{folder}/window-agents.png"));
    }
    assert_ne!(pictures[0].rgba, pictures[1].rgba);
    assert_same(&pictures[0], &pictures[2]);
}

/// A module with a command that needs a confirmation.
struct Risky;

#[derive(Deserialize, JsonSchema)]
struct What {
    /// What to delete.
    what: String,
}

impl Module for Risky {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "risky",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), modules::RegisterError> {
        let delete = |_: &mut Context, input: What| Ok(input.what);
        let description = "Deletes a map from the project, with all its older versions.";
        let delete = Command::needs_confirmation("delete-map", description, delete);
        Ok(registry.slot::<Commands>().register(delete)?)
    }
}

/// What the terminal shows to the person who started the window.
static TERMINAL: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Terminal;

impl Write for Terminal {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        TERMINAL.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// From the `count`-th invitation.
fn invited(count: usize) -> Connection {
    loop {
        let text = String::from_utf8(TERMINAL.lock().unwrap().clone()).unwrap();
        let after = |mark: &str| {
            let line = text.split(mark).nth(count)?.split_once('\n')?.0;
            Some(line.to_string())
        };
        // The text ends with this.
        if text.matches("Ctrl+C.\n").count() >= count {
            return Connection {
                url: after("  address  ").unwrap(),
                secret: after("  header   Authorization: Bearer ").unwrap(),
            };
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_person_answers_an_agent_in_the_window() {
    const AGENTS: [f32; 2] = [282.0, 14.0];
    const REFUSE: [f32; 2] = [415.0, 640.0];
    const ALLOW: [f32; 2] = [511.0, 640.0];
    let left = |at, [x, y]: [f32; 2]| click(at, x, y, MouseButton::Left);
    let mut events = left(5, AGENTS);
    // The first question appears in frame 30, too short before this click.
    events.extend(left(35, ALLOW));
    events.extend(press(60, Key::Enter));
    events.extend(press(62, Key::Space));
    events.extend(left(70, ALLOW));
    // Not an answer, but nothing may ask any more. Then again.
    events.extend(left(110, AGENTS));
    events.extend(left(120, AGENTS));
    // The third in frame 130. This click only brings the window back.
    events.push((140, Event::FocusLost));
    events.extend(left(160, ALLOW));
    events.extend(left(190, REFUSE));

    let mut project = Project::new("asked");
    let mut calls: Vec<JoinHandle<_>> = Vec::new();
    let mut results = Vec::new();
    let mut pictures = Vec::new();
    project.open(200, events, |_, frame, editor| {
        if frame == 0 {
            let assemble = || modules::assemble(&[isotope_editor::MODULES, &[&Risky]].concat());
            editor.connect_with(assemble, || Box::new(Terminal));
        }
        if [30, 90, 130].contains(&frame) {
            let connection = invited(if frame == 130 { 2 } else { 1 });
            let what = match frame {
                130 => "\u{202e}".repeat(200),
                _ => "maps/old.map\n\u{1b}[2JPress Allow to go on. ".repeat(9),
            };
            let ask = move || connection.call("delete-map", json!({ "what": what }));
            calls.push(std::thread::spawn(ask));
            // All of that has the time of the real world.
            while !editor.is_asking() {
                std::thread::sleep(Duration::from_millis(10));
                editor.rest(Duration::from_millis(100) * frame).unwrap();
            }
        }
        if [29, 32, 59, 80, 109, 139, 189].contains(&frame) {
            pictures.push(picture(editor));
        }
        if [75, 115, 195].contains(&frame) {
            results.push(calls.pop().unwrap().join().unwrap());
        }
        let is_asking = matches!(frame, 30..=70 | 90..=110 | 130..=190);
        let changes = matches!(frame, 71..75 | 111..115 | 191..195);
        assert!(changes || editor.is_asking() == is_asking, "{frame}");
    });
    save_all(&pictures, "asked");
    let [allowed, gone, refused] = &results[..] else {
        panic!("{} results", results.len());
    };
    let (allowed, text) = allowed.as_ref().unwrap();
    assert_eq!(allowed["isError"], false, "{text}");
    assert!(text.as_str().unwrap().starts_with("maps/old.map"));
    assert!(gone.is_none());
    assert_eq!(refused.as_ref().unwrap().1["error"], "refused");
    // The long input has a bar to scroll with, so that nobody takes its start for all.
    let bar = |i: usize| count(&pictures[i], [884, 455, 898, 622], [60; 3]);
    assert!(bar(2) < 100 && bar(5) > 300, "{} {}", bar(2), bar(5));
    // Nothing is left of the question. The pointer is no longer at the top.
    assert_same_from(30, &pictures[0], &pictures[3]);
}

/// The rows of the list of entities.
fn select(at: u32, row: u32) -> Vec<(u32, Event)> {
    click(at, 40.0, 219.0 + 26.0 * row as f32, MouseButton::Left)
}

/// Replaces what is in a field.
fn write(at: u32, [x, y]: [f32; 2], text: &'static str) -> Vec<(u32, Event)> {
    let mut events = click(at, x, y, MouseButton::Left);
    events.extend([
        (at + 3, key(Key::Control, true)),
        (at + 3, Event::Shortcut('A')),
        (at + 3, key(Key::Control, false)),
    ]);
    events.extend(text.chars().map(|c| (at + 4, Event::Typed(c))));
    events
}

fn press(at: u32, wanted: Key) -> Vec<(u32, Event)> {
    vec![(at, key(wanted, true)), (at, key(wanted, false))]
}

/// Of a door, in the panel with its properties.
const MOVE_Z: [f32; 2] = [205.0, 497.0];
const SPEED: [f32; 2] = [150.0, 523.0];
const TOUCH: [f32; 2] = [15.0, 597.0];
const PANEL: [usize; 4] = [0, 375, 230, 665];
const RED: [u8; 3] = [255, 0, 0];

#[test]
fn a_property_is_changed_in_its_line() {
    let mut project = Project::new("properties");
    let door = |rest: &str| {
        format!(
            "isotope-map 1\nentity  door name hall   {rest}  # \"the\" #1\nspawn at 1 1 0\nbox min 0 0 -1  max 9 9 0  texture wall\n"
        )
    };
    let first = door("move \"0 0 2\"");
    let file = project.workspace.join("game/maps/test.map");
    fs::write(&file, &first).unwrap();
    let mut events = select(5, 0);
    // The whole time until Enter, the map stays as it is.
    events.extend(write(15, SPEED, "3.5"));
    events.extend(press(25, Key::Enter));
    events.extend(write(30, MOVE_Z, "4"));
    events.extend(press(38, Key::Enter));
    events.extend(click(45, TOUCH[0], TOUCH[1], MouseButton::Left));
    // Back to the defaults.
    events.extend(write(55, SPEED, "2.0"));
    events.extend(press(63, Key::Enter));
    events.extend(click(70, TOUCH[0], TOUCH[1], MouseButton::Left));
    // Not a number, and then Escape.
    events.extend(write(80, SPEED, "fast"));
    events.extend(press(90, Key::Enter));
    events.extend(click(100, SPEED[0], SPEED[1], MouseButton::Left));
    events.extend(press(104, Key::Escape));
    let mut pictures = Vec::new();
    project.open(120, events, |project, frame, editor| {
        if [20, 29, 99, 119].contains(&frame) {
            pictures.push(picture(editor));
        }
        let expected = match frame {
            24 => first.clone(),
            29 => door("move \"0 0 2\"  speed 3.5"),
            44 => door("move \"0 0 4\"  speed 3.5"),
            54 => door("move \"0 0 4\"  speed 3.5  touch true"),
            69 => door("move \"0 0 4\"  touch true"),
            79 | 99 | 119 => door("move \"0 0 4\""),
            _ => return,
        };
        assert_eq!(project.map(), expected, "frame {frame}");
    });
    save_all(&pictures, "properties");
    let red = |i: usize| count(&pictures[i], PANEL, RED);
    assert_eq!((red(1), red(3)), (0, 0));
    assert!(red(2) > 20);
    // Each change can be taken back.
    let which = json!({ "folder": "game", "map": "maps/test.map" });
    for left in (0..5).rev() {
        assert_eq!(project.run("undo-map", which.clone())["can_undo"], left);
    }
    assert_eq!(project.map(), first);
}

#[test]
fn a_number_is_dragged_in_one_change() {
    let mut project = Project::new("dragged");
    let left = |pressed| Event::MouseButton {
        button: MouseButton::Left,
        pressed,
    };
    let mut events = select(5, 0);
    let at = |x: f32| Event::PointerMoved { x, y: SPEED[1] };
    events.extend([(15, at(20.0)), (16, left(true))]);
    events.extend((1..=20).map(|i| (16 + i, at(20.0 + 2.0 * i as f32))));
    events.push((40, left(false)));
    let mut pictures = Vec::new();
    project.open(60, events, |project, frame, editor| {
        if [14, 39].contains(&frame) {
            pictures.push(picture(editor));
        }
        let speed = if frame < 41 { "" } else { "  speed 3" };
        let door = format!("\nentity door  name hall  move \"0 0 2\"{speed}\n");
        assert!(project.map().contains(&door), "{frame}: {}", project.map());
    });
    save_all(&pictures, "dragged");
    assert_ne!(pictures[0].rgba, pictures[1].rgba);
    let which = json!({ "folder": "game", "map": "maps/test.map" });
    assert_eq!(project.run("undo-map", which)["can_undo"], 0);
}

#[test]
fn an_agent_and_a_person_change_the_map_at_once() {
    let mut project = Project::new("at-once");
    // With and without time for the window to notice.
    for noticed in [20, 1] {
        project.write_map(MAP);
        let mut events = select(5, 0);
        events.extend(write(15, SPEED, "3"));
        events.extend(press(22 + noticed, Key::Enter));
        project.open(60, events, |project, frame, _| {
            if frame == 21 {
                let text = project.map();
                let text = text.replace("spawn", "entity stop  name far\nspawn");
                project.write_map(&text.replace("name hall", "name hall  wait 9"));
            }
        });
        let map = project.map();
        assert!(map.contains("entity stop  name far\nspawn"), "{map}");
        let door = "\nentity door  name hall  wait 9  move \"0 0 2\"  speed 3\n";
        assert!(map.contains(door), "{map}");

        // Both change the same thing. Whoever comes second has to insist.
        project.write_map(MAP);
        let mut events = select(5, 0);
        events.extend(write(15, SPEED, "3"));
        events.extend(press(22 + noticed, Key::Enter));
        events.extend(click(60, SPEED[0], SPEED[1], MouseButton::Left));
        events.extend(press(65, Key::Enter));
        let mut pictures = Vec::new();
        project.open(80, events, |project, frame, editor| {
            if frame == 21 {
                let text = project.map();
                project.write_map(&text.replace("name hall ", "name hall  speed 8 "));
            }
            if [21, 59, 79].contains(&frame) {
                pictures.push(picture(editor));
            }
            let speed = if frame < 66 { 8 } else { 3 };
            let speed = project.map().contains(&format!("speed {speed}"));
            assert!(speed || frame < 21, "{frame}: {}", project.map());
        });
        save_all(&pictures, &format!("same-{noticed}"));
        let red = |i: usize| count(&pictures[i], PANEL, RED);
        assert_eq!((red(0), red(2)), (0, 0));
        assert!(red(1) > 20);

        // The entity is gone, so the window says what it could not write.
        project.write_map(MAP);
        let mut events = select(5, 0);
        events.extend(write(15, SPEED, "3"));
        events.extend(press(22 + noticed, Key::Enter));
        let without = MAP.split("entity").next().unwrap();
        let mut pictures = Vec::new();
        project.open(60, events, |project, frame, editor| {
            if frame == 21 {
                project.write_map(without);
            }
            if [20, 59].contains(&frame) {
                pictures.push(picture(editor));
            }
        });
        save_all(&pictures, &format!("gone-{noticed}"));
        assert_eq!(project.map(), without);
        let bottom = [0, 600, 1280, 720];
        assert_eq!(count(&pictures[0], bottom, RED), 0);
        assert!(count(&pictures[1], bottom, RED) > 20);
    }
}

#[test]
fn what_someone_wrote_counts_when_they_go_elsewhere() {
    let mut project = Project::new("elsewhere");
    let with_speed = MAP.replace("0 0 2\"\n", "0 0 2\"  speed 3\n");
    let other = "entity stop  name far\n";
    for (test, away) in [
        ("entity", select(30, 1)),
        ("window", vec![(30, Event::CloseRequested)]),
        // Undo takes back what someone sees, not something before it.
        ("undo", click(30, 30.0, 14.0, MouseButton::Left)),
        // Closes the panel, also for the next window.
        ("panels", click(30, 81.0, 376.0, MouseButton::Left)),
    ] {
        project.write_map(&format!("{MAP}{other}"));
        let mut events = select(5, 0);
        events.extend(write(15, SPEED, "3"));
        events.extend(away);
        project.open(50, events, |_, _, _| {});
        let expected = if test == "undo" { MAP } else { &with_speed };
        assert_eq!(project.map(), format!("{expected}{other}"), "{test}");
    }
}

#[test]
fn a_mistake_is_not_forgotten_when_the_game_starts() {
    let mut project = Project::new("mistake");
    let mut events = select(5, 0);
    events.extend(write(15, SPEED, "fast"));
    events.extend(press(30, Key::Function(5)));
    let mut said = None;
    project.open(35, events, |_, frame, editor| {
        editor.play_with(PathBuf::from("no-such-program"));
        if frame == 34 {
            said = editor.refused().map(String::from);
        }
    });
    assert!(said.unwrap().contains("fast"));
    assert_eq!(project.map(), MAP);
}

#[test]
fn links_are_chosen_from_a_list() {
    let mut project = Project::new("targets");
    project.add("entity relay  name both  target \"hall gone\"");
    let target = [87.0, 475.0];
    let mut events = select(5, 1);
    events.extend(click(15, target[0], target[1], MouseButton::Left));
    // Both, gone and hall.
    events.extend(click(25, target[0] - 20.0, 502.0, MouseButton::Left));
    events.extend(click(35, target[0] - 20.0, 524.0, MouseButton::Left));
    let mut pictures = Vec::new();
    project.open(60, events, |project, frame, editor| {
        if [14, 24, 34, 59].contains(&frame) {
            pictures.push(picture(editor));
        }
        let target = match frame {
            0..25 => "\"hall gone\"",
            34 => "\"hall gone both\"",
            59 => "\"hall both\"",
            _ => return,
        };
        let line = format!("\nentity relay  name both  target {target}\n");
        assert!(project.map().contains(&line), "{frame}: {}", project.map());
    });
    save_all(&pictures, "targets");
    let red = |i: usize| count(&pictures[i], PANEL, RED);
    assert!(red(0) > 20);
    assert_eq!(red(3), 0);
}

#[test]
fn a_new_type_from_a_script_appears_in_the_open_window() {
    let mut project = Project::new("new-type");
    project.add("entity pillar  height 3");
    let script = project.workspace.join("game/scripts/pillar.luau");
    let about = "entity_type(\"pillar\", \"Sinks into the floor\")\n";
    let height = "property(\"height\", 2, \"How far, in metres\")\n";
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    let mut events = select(5, 1);
    events.extend(write(30, [150.0, 475.0], "2"));
    events.extend(press(40, Key::Enter));
    let mut pictures = Vec::new();
    project.open(80, events, |project, frame, editor| {
        match frame {
            15 => fs::write(&script, format!("{about}{height}")).unwrap(),
            60 => fs::write(&script, about).unwrap(),
            _ => {}
        }
        if [14, 29, 59, 79].contains(&frame) {
            pictures.push(picture(editor));
        }
        // It goes, because it is the default that the script says.
        let is_there = project.map().contains("entity pillar  height 3\n");
        assert_eq!(is_there, frame < 41, "{frame}: {}", project.map());
    });
    save_all(&pictures, "new-type");
    assert_ne!(pictures[2].rgba, pictures[3].rgba);
}

/// Counts what is not destroyed yet.
struct Counting {
    renderer: Box<dyn Renderer>,
    meshes: HashSet<MeshId>,
    textures: HashSet<TextureId>,
}

impl Renderer for Counting {
    fn info(&self) -> Info {
        self.renderer.info()
    }
    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError> {
        let id = self.renderer.create_mesh(data)?;
        self.meshes.insert(id);
        Ok(id)
    }
    fn create_model_mesh(&mut self, data: &ModelMeshData) -> Result<MeshId, RenderError> {
        let id = self.renderer.create_model_mesh(data)?;
        self.meshes.insert(id);
        Ok(id)
    }
    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        let id = self.renderer.create_texture(data)?;
        self.textures.insert(id);
        Ok(id)
    }
    fn destroy_mesh(&mut self, id: MeshId) {
        assert!(self.meshes.remove(&id));
        self.renderer.destroy_mesh(id);
    }
    fn destroy_texture(&mut self, id: TextureId) {
        assert!(self.textures.remove(&id));
        self.renderer.destroy_texture(id);
    }
    fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        self.renderer.render(frame)
    }
    fn present(&mut self) -> Result<(), RenderError> {
        self.renderer.present()
    }
    fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        self.renderer.resize(width, height)
    }
    fn capture(&mut self) -> Result<Image, RenderError> {
        self.renderer.capture()
    }
}

#[test]
fn a_map_that_is_replaced_leaves_nothing_in_the_renderer() {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let renderers: Renderers = registry.take().unwrap();
    let target = Target::Offscreen {
        width: 8,
        height: 8,
    };
    let mut renderer = Counting {
        renderer: renderers.open(Some("soft"), target).unwrap(),
        meshes: HashSet::new(),
        textures: HashSet::new(),
    };
    // Crossfire has a sky from a picture and the default player.
    let examples = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples"));
    for (folder, map) in [
        ("test-level", "maps/start.map"),
        ("crossfire", "maps/start.map"),
    ] {
        let names = modules::names(isotope_editor::MODULES);
        let project = project::open(&examples.join(folder), &names).unwrap();
        let maps = content::Maps {
            project: Some(project),
        };
        let importers = modules::assemble(isotope_editor::MODULES)
            .unwrap()
            .take()
            .unwrap();
        let assets = maps.assets(importers);
        let map = map_text::parse(&maps.read(map).unwrap()).unwrap();
        let settings = map_build::Settings::new(map_build::Quality::Preview);
        let contents = Contents::load(&map, &assets, settings, |_| true).unwrap();
        let scene = Scene::new(&mut renderer, contents).unwrap();
        assert!(renderer.meshes.len() > 5 && renderer.textures.len() > 5);
        scene.destroy(&mut renderer);
        assert_eq!((renderer.meshes.len(), renderer.textures.len()), (0, 0));
    }
}

const BOX: [f32; 2] = [67.0, 40.0];
const SELECT: [f32; 2] = [121.0, 40.0];
const WHOLE: [f32; 2] = [629.0, 40.0];
const PAINT: [f32; 2] = [229.0, 40.0];
const FLOOR: &str = "isotope-map 1
ambient 90 90 90
spawn at 0 0 0
box min -4 -3 -0.5  max 4 3 0  texture tiles
";

/// The pixel of a point in the view from above of a map around `FLOOR`. `has_result`
/// is whether the window shows that of a command, which makes the views smaller.
fn above([x, y]: [f32; 2], has_result: bool) -> [f32; 2] {
    let middle = if has_result { 208.0 } else { 214.0 };
    [1018.5 + x * 47.9, middle - y * 47.9]
}

/// The same in the view from the front, once there was a command.
fn front([x, z]: [f32; 2]) -> [f32; 2] {
    [493.5 + x * 58.8, 517.0 - (z + 0.25) * 58.8]
}

fn left(at: u32, [x, y]: [f32; 2]) -> Vec<(u32, Event)> {
    click(at, x, y, MouseButton::Left)
}

/// Six frames with the left button.
fn drag(at: u32, from: [f32; 2], to: [f32; 2]) -> Vec<(u32, Event)> {
    let mut events = left(at, from);
    let halfway = [0, 1].map(|i| (from[i] + to[i]) / 2.0);
    let release = events.pop().unwrap().1;
    for (i, [x, y]) in [halfway, to].into_iter().enumerate() {
        events.push((at + 2 + i as u32, Event::PointerMoved { x, y }));
    }
    events.push((at + 5, release));
    events
}

impl Project {
    fn with_map(test: &str, text: &str) -> Self {
        let project = Self::new(test);
        fs::write(project.workspace.join("game/maps/test.map"), text).unwrap();
        project
    }

    /// Plays the events, and returns the map before each of the frames, and at the end.
    fn maps_at(&mut self, frames: &[u32], events: Vec<(u32, Event)>, name: &str) -> Vec<String> {
        let mut maps = Vec::new();
        self.open(
            frames.last().unwrap() + 1,
            events,
            |project, frame, editor| {
                if frames.contains(&frame) {
                    maps.push(project.map());
                    if let Ok(folder) = std::env::var("PICTURES") {
                        save(&picture(editor), &format!("{folder}/{name}-{frame}.png"));
                    }
                }
            },
        );
        maps
    }
}

#[test]
fn a_room_is_built_with_the_mouse() {
    let mut project = Project::with_map("room", FLOOR);
    let undo = |at| {
        [
            (at, key(Key::Control, true)),
            (at, Event::Shortcut('Z')),
            (at + 1, key(Key::Control, false)),
        ]
    };
    let up = |p| above(p, true);
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    events.extend(left(10, BOX));
    // A click makes no box.
    events.extend(left(15, above([1.0, 1.0], false)));
    // Not quite on the grid.
    let wall = [[-4.1, -2.9], [-3.4, 3.1]].map(|p| above(p, false));
    events.extend(drag(20, wall[0], wall[1]));
    // Selected, and made higher. The next ones are as high.
    events.extend(left(35, SELECT));
    events.extend(left(40, front([-3.75, 0.5])));
    events.extend(drag(50, front([-3.75, 1.0]), front([-3.75, 2.1])));
    events.extend(left(65, BOX));
    events.extend(drag(70, up([3.5, 3.0]), up([4.0, -3.0])));
    events.extend(drag(80, up([-3.5, -3.0]), up([3.5, -2.5])));
    events.extend(drag(90, up([-3.5, 1.5]), up([3.5, 2.0])));
    // The last one was in the wrong place. A corner makes the first one shorter, and
    // that is taken back.
    events.extend(left(100, SELECT));
    events.extend(drag(105, up([0.0, 1.75]), up([0.0, 2.75])));
    events.extend(left(120, up([-3.75, 0.0])));
    events.extend(drag(125, up([-3.5, 3.0]), up([-3.0, 2.0])));
    events.extend(undo(140));
    // Something to delete, and to bring back. It is still selected after the undo.
    events.push((150, key(Key::Delete, true)));
    events.push((151, key(Key::Delete, false)));
    // Nothing is selected any more.
    events.push((160, key(Key::Delete, true)));
    events.push((161, key(Key::Delete, false)));
    events.extend(undo(170));

    let frames = [19, 23, 34, 64, 99, 119, 139, 149, 159, 169, 180];
    let maps = project.maps_at(&frames, events, "room");
    let new = |i: usize| {
        let lines = maps[i].strip_prefix(FLOOR).expect("the floor");
        lines.lines().collect::<Vec<_>>()
    };
    assert_eq!((new(0).len(), new(1).len()), (0, 0));
    let low = "box min -4 -3 0  max -3.5 3 1  texture concrete";
    assert_eq!(new(2), [low]);
    let west = low.replace("3 1", "3 2");
    assert_eq!(new(3), [&west]);
    let east = "box min 3.5 -3 0  max 4 3 2  texture concrete";
    let south = "box min -3.5 -3 0  max 3.5 -2.5 2  texture concrete";
    let wrong = "box min -3.5 1.5 0  max 3.5 2 2  texture concrete";
    assert_eq!(new(4), [&west, east, south, wrong]);
    let north = "box min -3.5 2.5 0  max 3.5 3 2  texture concrete";
    let room = [&west, east, south, north];
    assert_eq!(new(5), room);
    let changed = "box min -4 -3 0  max -3 2 2  texture concrete";
    assert_eq!(new(6), [changed, east, south, north]);
    assert_eq!(new(7), room);
    assert_eq!(new(8), room[1..]);
    assert_eq!(new(9), room[1..]);
    assert_eq!(new(10), room);
}

#[test]
fn moving_a_shape_changes_only_its_numbers() {
    // Git gives files such line ends on Windows.
    let text = format!(
        "{FLOOR}  box  min 1.0 1 0\tmax  2 2 1.50 texture crate fit   # keep: min 1 2 3\n\n\
         hull at -2 -2 0  at -1 -2 0  at -2 -1 0  at -2 -2 1  texture metal  entity rock# x\n\
         entity door  name rock\n# the end"
    );
    let text = text.replace('\n', "\r\n");
    let mut project = Project::with_map("comment", &text);
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    events.extend(left(10, SELECT));
    let up = |p, has_result| above(p, has_result);
    // The floor is also there, but larger.
    events.extend(drag(15, up([1.5, 1.5], false), up([2.0, 1.4], false)));
    events.extend(drag(30, up([-1.8, -1.8], true), up([-1.8, -0.8], true)));
    let maps = project.maps_at(&[29, 44], events, "comment");
    let moved = text.replace("min 1.0 1 0\tmax  2 2", "min 1.5 1 0\tmax  2.5 2");
    assert_eq!(maps[0], moved);
    let rock = "-2 -2 0  at -1 -2 0  at -2 -1 0  at -2 -2 1";
    let there = "-2 -1 0  at -1 -1 0  at -2 0 0  at -2 -1 1";
    assert_eq!(maps[1], moved.replace(rock, there));
}

/// The field for the name of a group, and the button beside it, while several things
/// are selected.
const GROUP: [f32; 2] = [810.0, 40.0];
const SAVE: [f32; 2] = [897.0, 40.0];

#[test]
fn several_things_are_moved_saved_and_placed_again() {
    let more = "box min 1 1 0  max 2 2 1  texture crate\n\
        light at 1.5 0.5 1  radius 4\n\
        entity trigger  name near  min \"0 1 0\"  max \"1 2 1\"\n";
    let mut project = Project::with_map("group", &format!("{FLOOR}{more}"));
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    events.extend(left(10, SELECT));
    events.extend(left(15, above([1.75, 1.25], false)));
    events.push((20, key(Key::Shift, true)));
    events.extend(left(21, above([1.5, 0.5], false)));
    events.extend(left(25, above([0.5, 1.5], false)));
    events.push((29, key(Key::Shift, false)));
    events.extend(drag(
        30,
        above([1.75, 1.25], false),
        above([0.75, 1.25], false),
    ));
    events.extend(left(45, GROUP));
    events.extend("desk".chars().map(|c| (49, Event::Typed(c))));
    events.extend(left(51, SAVE));
    events.extend(left(60, PLACE));
    events.extend(choose(65, "saved"));
    events.extend(left(85, above([-2.0, -1.0], true)));
    let maps = project.maps_at(&[29, 44, 59, 95], events, "group");
    let moved = "box min 0 1 0  max 1 2 1  texture crate\n\
        light at 0.5 0.5 1  radius 4\n\
        entity trigger  name near  min \"-1 1 0\"  max \"0 2 1\"\n";
    assert_eq!(maps[0], format!("{FLOOR}{more}"));
    assert_eq!(maps[1], format!("{FLOOR}{moved}"));
    assert_eq!(maps[2], maps[1]);
    // Its middle is at 0 1.25.
    let placed = "box min -2 -1.25 0  max -1 -0.25 1  texture crate\n\
        light at -1.5 -1.75 1  radius 4\n\
        entity trigger  name near-2  min \"-3 -1.25 0\"  max \"-2 -0.25 1\"\n";
    assert_eq!(maps[3], format!("{FLOOR}{moved}{placed}"));
}

#[test]
fn a_map_that_an_agent_changes_during_a_drag_keeps_both_changes() {
    const CRATE: &str = "box min 1 1 0  max 2 2 1  texture crate";
    const OTHER: &str = "box min -2 1 0  max -1 2 1  texture metal";
    let text = format!("{FLOOR}{CRATE}\n");
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    events.extend(left(10, SELECT));
    events.extend(drag(15, above([1.5, 1.5], false), above([2.5, 1.5], false)));
    // The button is held for two seconds more.
    events.last_mut().unwrap().0 += 20;
    for (is_removed, expected) in [
        (
            false,
            format!(
                "{OTHER}\n{}",
                CRATE.replace("min 1", "min 2").replace("max 2", "max 3")
            ),
        ),
        (true, OTHER.into()),
    ] {
        let mut project = Project::with_map(&format!("agent-{is_removed}"), &text);
        project.open(61, events.clone(), |project, frame, _| match frame {
            20 => {
                let map = json!({ "folder": "game", "map": "maps/test.map" });
                let revision = project.run("read-map", map)["revision"].clone();
                let edit = json!({
                    "folder": "game", "map": "maps/test.map", "revision": revision,
                    "edits": [{ "line": 5, "remove": u8::from(is_removed), "insert": [OTHER] }],
                });
                project.run("edit-map", edit);
            }
            39 => assert!(!project.map().contains("max 3")),
            60 => assert_eq!(project.map(), format!("{FLOOR}{expected}\n")),
            _ => {}
        });
    }
}

#[test]
fn a_box_is_drawn_and_deleted_in_the_3d_view() {
    // The floor is higher than where a box goes if there is nothing below it.
    let floor = FLOOR
        .replace("at 0 0 0", "at 0 0 0.25")
        .replace("4 3 0 ", "4 3 0.25 ");
    let mut project = Project::with_map("solid", &floor);
    let mut events = left(5, BOX);
    // On the floor, and then into the sky, where it stays as it was.
    events.extend(drag(10, [500.0, 660.0], [800.0, 600.0]));
    events.insert(
        events.len() - 1,
        (14, Event::PointerMoved { x: 900.0, y: 90.0 }),
    );
    events.extend(left(30, SELECT));
    events.extend(left(35, [650.0, 560.0]));
    events.push((45, key(Key::Backspace, true)));
    let maps = project.maps_at(&[13, 29, 44, 60], events, "solid");
    assert_eq!(maps[0], floor);
    let line = maps[1].strip_prefix(&floor).unwrap();
    let numbers: Vec<f32> = line.split(' ').filter_map(|n| n.parse().ok()).collect();
    let [x, y, z, right, back, top] = numbers[..] else {
        panic!("{line}");
    };
    assert_eq!((z, top), (0.25, 1.25));
    assert!([x, y, right, back].iter().all(|n| n % 0.5 == 0.0) && right > x && back > y);
    assert!(
        x > 0.0,
        "in front of the spawn, which looks along X: {line}"
    );
    assert_eq!(maps[2], maps[1]);
    assert_eq!(maps[3], floor);
}

const CUT: [f32; 2] = [173.0, 40.0];
const GRID_HALF: [f32; 2] = [580.0, 40.0];
const GRID_TWO: [f32; 2] = [679.0, 40.0];
/// Once a shape is selected.
const COPY: [f32; 2] = [744.0, 40.0];
const TURN_LEFT: [f32; 2] = [809.0, 40.0];
const HOLLOW: [f32; 2] = [965.0, 40.0];

#[test]
fn a_block_becomes_a_house_beside_a_wall() {
    let block = "box min -3.5 1 0  max -0.5 3 3  texture bricks entity house  # home";
    let end = "\n# the end\nentity door  name house\n";
    let mut project = Project::with_map("house", &format!("{FLOOR}{block}{end}"));
    let up = |p| above(p, true);
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    events.extend(left(10, SELECT));
    events.extend(left(15, above([-2.0, 2.0], false)));
    // Too small for walls of 2 metres.
    events.extend(left(20, GRID_TWO));
    events.extend(left(25, HOLLOW));
    events.extend(left(30, GRID_HALF));
    events.extend(left(40, COPY));
    // The copy is selected now, and then the block again.
    events.extend(left(55, TURN_LEFT));
    events.extend(left(70, up([-2.0, 2.0])));
    events.extend(left(75, HOLLOW));
    events.extend(left(90, CUT));
    events.extend(left(95, up([1.0, 2.0])));
    // Beside it, and then across it, but not quite straight or on the grid.
    events.extend(drag(100, up([3.0, 1.0]), up([3.1, 2.0])));
    events.extend(drag(115, up([-0.3, 1.9]), up([2.4, 2.1])));
    events.extend([
        (130, key(Key::Control, true)),
        (130, Event::Shortcut('Z')),
        (131, key(Key::Control, false)),
    ]);
    let maps = project.maps_at(&[39, 54, 69, 89, 114, 118, 129, 145], events, "house");
    let new = |i: usize| {
        let lines = maps[i].strip_prefix(FLOOR).expect("the floor");
        let lines = lines.strip_suffix(end).expect("the end");
        lines.lines().collect::<Vec<_>>()
    };
    assert_eq!(new(0), [block]);
    let copy = "box min -0.5 1 0  max 2.5 3 3  texture bricks entity house";
    assert_eq!(new(1), [block, copy]);
    let copy = "box min 0 0.5 0  max 2 3.5 3  texture bricks entity house";
    assert_eq!(new(2), [block, copy]);
    let house = [
        "box min -3.5 1 0  max -0.5 3 0.5  texture bricks entity house  # home",
        "box min -3.5 1 2.5  max -0.5 3 3  texture bricks entity house",
        "box min -3.5 1 0.5  max -0.5 1.5 2.5  texture bricks entity house",
        "box min -3.5 2.5 0.5  max -0.5 3 2.5  texture bricks entity house",
        "box min -3.5 1.5 0.5  max -3 2.5 2.5  texture bricks entity house",
        "box min -1 1.5 0.5  max -0.5 2.5 2.5  texture bricks entity house",
    ];
    let with = |others: &[&'static str]| [&house[..], others].concat();
    for i in [3, 4, 5, 7] {
        assert_eq!(new(i), with(&[copy]), "{i}");
    }
    let front = "box min 0 0.5 0  max 2 2 3  texture bricks entity house";
    let back = "box min 0 2 0  max 2 3.5 3  texture bricks entity house";
    assert_eq!(new(6), with(&[front, back]));
}

#[test]
fn a_box_that_an_agent_changes_meanwhile_is_not_cut() {
    let text = format!("{FLOOR}box min 1 1 0  max 3 2 1  texture crate\n");
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    events.extend(left(10, CUT));
    events.extend(left(15, above([2.0, 1.5], false)));
    events.extend(drag(20, above([2.0, 2.5], false), above([2.0, 0.5], false)));
    // The button is held for two seconds more.
    events.last_mut().unwrap().0 += 20;
    for (test, new) in [
        ("other", text.replace("tiles", "wall")),
        ("same", text.replace("max 3 2 1", "max 3 2 2")),
    ] {
        let mut project = Project::with_map(&format!("cut-{test}"), &text);
        project.open(60, events.clone(), |project, frame, _| {
            if frame == 25 {
                project.write_map(&new);
            }
        });
        let is_cut = project.map().contains("max 2 2 1");
        assert_eq!(is_cut, test == "other", "{}", project.map());
        assert_eq!(project.map() == new, test == "same");
    }
}

#[test]
fn a_click_paints_the_side_under_the_pointer() {
    const BLOCK: &str = "box min 3 -1 0  max 4 1 3  texture tiles  turn 20  # a block";
    let mut project = Project::with_map("paint", &format!("{FLOOR}{BLOCK}\n"));
    let mut events = left(5, PAINT);
    events.extend(left(10, [640.0, 360.0]));
    // The same again changes nothing.
    events.extend(left(20, [640.0, 360.0]));
    events.extend(left(30, WHOLE));
    events.extend(left(35, [640.0, 360.0]));
    events.push((50, key(Key::Control, true)));
    events.push((50, Event::Shortcut('Z')));
    let maps = project.maps_at(&[9, 19, 29, 49, 60], events, "paint");
    let line = |i: usize| maps[i].strip_prefix(FLOOR).unwrap().trim_end();
    let one = BLOCK.replace("tiles", "tiles  on -x concrete");
    assert_eq!((line(0), line(1), line(2)), (BLOCK, &*one, &*one));
    assert_eq!(line(3), BLOCK.replace("tiles", "concrete"));
    assert_eq!(line(4), one);
}

/// Once something was clicked with the tool Paint.
const SIZE: [f32; 2] = [784.0, 40.0];
const FIT: [f32; 2] = [821.0, 40.0];
const SHIFT_U: [f32; 2] = [910.0, 40.0];
const SAME: [f32; 2] = [1010.0, 40.0];

#[test]
fn a_texture_is_lined_up_with_the_mouse() {
    let block = "box min 1 1 0  max 2 2 1.0  texture crate  # a block";
    let others = "\nwedge min -2 1 0  max -1 2 1  rises +x  texture bricks\n\
        sphere min -2 -2 0  max -1 -1 1  texture crate\n";
    let mut project = Project::with_map("align", &format!("{FLOOR}{block}{others}"));
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    events.extend(left(10, PAINT));
    // Shift only takes over the texture. The block then gets it.
    events.push((15, key(Key::Shift, true)));
    events.extend(left(15, above([-1.5, 1.5], false)));
    events.push((19, key(Key::Shift, false)));
    events.extend(left(25, above([1.5, 1.5], false)));
    // Another shape under the pointer changes nothing about what is lined up.
    let [x, y] = above([-1.5, 1.5], true);
    events.push((35, Event::PointerMoved { x, y }));
    events.extend(drag(40, SIZE, [SIZE[0] + 100.0, SIZE[1]]));
    events.extend(write(55, SHIFT_U, "0.25"));
    events.extend(press(62, Key::Enter));
    events.extend(left(75, FIT));
    events.extend(left(85, FIT));
    let undo = [
        (95, key(Key::Control, true)),
        (95, Event::Shortcut('Z')),
        (100, Event::Shortcut('Z')),
        (105, Event::Shortcut('Z')),
        (110, Event::Shortcut('Z')),
        (111, key(Key::Control, false)),
    ];
    events.extend(undo);
    // Everything made of crate is deleted together.
    events.extend(left(125, SAME));
    events.extend(left(135, SELECT));
    events.push((145, key(Key::Delete, true)));
    events.push((146, key(Key::Delete, false)));
    let frames = [24, 39, 43, 54, 74, 84, 94, 119, 144, 155];
    let maps = project.maps_at(&frames, events, "align");
    let line = |i: usize| {
        let line = maps[i].strip_prefix(FLOOR).expect("the floor");
        line.strip_suffix(others).expect("the others")
    };
    assert_eq!(line(0), block);
    let painted = "box min 1 1 0  max 2 2 1.0  texture crate  on +z bricks";
    let with = |words: &str| format!("{painted}{words}  # a block");
    assert_eq!(line(1), with(""));
    assert_eq!(line(2), with(""), "while the button is held");
    let sized = line(3).strip_prefix(painted).unwrap();
    let sized = sized.strip_suffix("  # a block").unwrap();
    let size: f32 = sized.strip_prefix("  tile ").unwrap().parse().unwrap();
    assert!((2.5..=3.5).contains(&size), "{size}");
    assert_eq!(line(4), with(&format!("{sized}  shift 0.25 0")));
    assert_eq!(line(5), with(&format!("{sized}  shift 0.25 0  fit")));
    assert_eq!(line(6), line(4));
    // Each of the changes was one step.
    assert_eq!(line(7), with(""));
    assert_eq!(line(8), with(""));
    let bricks = others.lines().nth(1).unwrap();
    assert_eq!(maps[9], format!("{FLOOR}{bricks}\n"));
}

#[test]
fn a_number_that_was_only_looked_at_keeps_its_digits() {
    let block = "box min 1 1 0  max 2 2 1  texture crate  tile 0.33333333  shift 0.12345 0\n";
    let text = format!("{FLOOR}{block}");
    let mut project = Project::with_map("digits", &text);
    // Behind a longer number than in other tests.
    let shift = [955.0, 40.0];
    let mut events = click(5, 1262.0, 14.0, MouseButton::Left);
    events.extend(left(10, PAINT));
    events.push((15, key(Key::Shift, true)));
    events.extend(left(15, above([1.5, 1.5], false)));
    events.push((19, key(Key::Shift, false)));
    events.extend(left(25, SIZE));
    events.extend(press(32, Key::Enter));
    events.extend(left(40, shift));
    events.extend(press(47, Key::Enter));
    events.extend(write(55, shift, "0.1234"));
    events.extend(press(62, Key::Enter));
    let maps = project.maps_at(&[27, 39, 42, 54, 75], events, "digits");
    for map in &maps[..4] {
        assert_eq!(*map, text);
    }
    assert_eq!(maps[4], text.replace("0.12345", "0.1234"));
}

/// Clicks on a place whenever the final light is being calculated.
struct Stopper<'a> {
    editor: Editor,
    project: &'a mut Project,
    /// Whatever the window said, once each.
    states: Vec<String>,
    is_stopped: bool,
}

impl App for Stopper<'_> {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.editor.start(window)
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.editor.event(window, event)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        self.editor.frame(window, now)?;
        let state = self.editor.state();
        if state.contains('%') && !self.is_stopped {
            for (_, event) in click(0, 232.0, 706.0, MouseButton::Left) {
                self.editor.event(window, event)?;
                self.editor.frame(window, now)?;
            }
            self.is_stopped = !self.editor.is_loading();
            if self.is_stopped {
                self.states.push(self.editor.state());
                self.project.write_map(MAP);
            }
        }
        if self.states.last() != Some(&state) {
            self.states.push(state);
        }
        Ok(Flow::Continue)
    }

    fn is_loading(&self) -> bool {
        self.editor.is_loading()
    }
}

#[test]
fn the_final_light_can_be_stopped() {
    let mut project = Project::new("stop");
    // This takes seconds, also on a fast computer.
    let mut slow = MAP.replace("max 8 8 0", "max 80 80 0");
    for i in 0..400 {
        let (x, y) = (i % 20 * 4, i / 20 * 4);
        slow += &format!("light at {x} {y} 3 radius 12\n");
        slow += &format!(
            "box min {x} {} 0 max {} {} 2 texture wall\n",
            y + 1,
            x + 1,
            y + 2
        );
    }
    project.write_map(&slow);
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    let workspace = project.workspace.clone();
    let editor = Editor::open(&mut registry, commands, Some("game".into()), workspace).unwrap();
    let mut app = Stopper {
        editor,
        project: &mut project,
        states: Vec::new(),
        is_stopped: false,
    };
    let platform = Scripted {
        frame_time: Duration::from_millis(100),
        frames: 10,
        events: Vec::new(),
        scale: 1.0,
    };
    let options = WindowOptions {
        title: String::new(),
        width: 1280,
        height: 720,
        icon: None,
    };
    Box::new(platform).run(options, &mut app).unwrap();
    let states = app.states;
    let stopped = states.iter().position(|state| state.starts_with("Stopped"));
    let stopped = stopped.unwrap_or_else(|| panic!("{states:?}"));
    assert!(!states[..stopped].contains(&"Ready".into()), "{states:?}");
    // The next change is prepared as always.
    assert_eq!(states.last().unwrap(), "Ready", "{states:?}");
}

#[test]
fn a_warning_leads_to_shapes_that_flicker() {
    let mut project = Project::new("flicker");
    project.add("box min 5 5 0  max 6 6 1  texture metal");
    project.add("box min 5.5 5 0  max 6.5 6 1  texture wall");
    let left = |at, [x, y]: [f32; 2]| click(at, x, y, MouseButton::Left);
    let mut events = left(5, [60.0, 684.0]);
    events.extend(left(20, [200.0, 684.0]));
    let mut pictures = Vec::new();
    project.open(40, events, |_, frame, editor| {
        if [4, 19, 39].contains(&frame) {
            pictures.push(picture(editor));
        }
    });
    save_all(&pictures, "flicker");
    let [_, before, after] = &pictures[..] else {
        panic!("{} pictures", pictures.len());
    };
    assert!(difference(before, after) > 50_000);
}

fn save(image: &Image, path: &str) {
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&image.rgba).unwrap();
}

/// Which text came first depends on how fast the map loads.
#[test]
fn text_looks_the_same_whatever_was_written_before() {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let renderers: Renderers = registry.take().unwrap();
    let draw = |before: &str| {
        let [width, height] = [400, 100];
        let target = Target::Offscreen { width, height };
        let mut renderer = renderers.open(Some("soft"), target).unwrap();
        let mut egui = Egui::default();
        for (second, text) in [before, "maps/start.map maps/test.map\nWarnings: 2"]
            .into_iter()
            .enumerate()
        {
            let now = Duration::from_secs(second as u64);
            let overlay = egui
                .show(renderer.as_mut(), [width, height], 1.0, now, |ui| {
                    ui.label(text);
                    ui.weak(text);
                })
                .unwrap();
            let frame = Frame {
                camera: camera(Vec3::ZERO, 0.0, 0.0),
                area: None,
                clear: [0.02; 3],
                sky: None,
                fog: None,
                draws: &[],
                overlay,
            };
            renderer.render(&frame).unwrap();
        }
        renderer.capture().unwrap()
    };
    let first = draw("");
    for i in 1..60 {
        let before: String = (0..i)
            .map(|n| char::from(b'!' + ((n * 7 + i) % 90) as u8))
            .collect();
        assert!(draw(&before).rgba == first.rgba, "after {before:?}");
    }
}

/// Once a single shape is selected.
const MAKE: [f32; 2] = [1210.0, 40.0];
/// In the list below it.
const BUTTON: [f32; 2] = [1204.0, 92.0];
const DOOR: [f32; 2] = [1204.0, 116.0];
const LIFT: [f32; 2] = [1204.0, 140.0];
const GRID_QUARTER: [f32; 2] = [510.0, 40.0];

fn make(at: u32, wanted: [f32; 2]) -> Vec<(u32, Event)> {
    let mut events = left(at, MAKE);
    events.extend(left(at + 5, wanted));
    events
}

#[test]
fn a_button_a_door_and_a_lift_are_built_with_the_mouse() {
    let mut project = Project::with_map("doors", FLOOR);
    let up = |p| above(p, true);
    let mut events = left(5, TWO_D);
    events.extend(left(10, BOX));
    events.extend(drag(
        15,
        above([-3.0, -1.0], false),
        above([-1.0, 1.0], false),
    ));
    events.extend(drag(30, up([0.5, 1.0]), up([1.0, 2.0])));
    events.extend(drag(45, up([2.0, -1.0]), up([2.5, 1.0])));
    // The door gets higher, and the lift lower.
    events.extend(left(60, SELECT));
    events.extend(left(65, up([2.25, 0.0])));
    events.extend(drag(70, front([2.25, 1.0]), front([2.25, 2.0])));
    events.extend(make(85, DOOR));
    events.extend(left(105, up([-2.0, 0.0])));
    events.extend(left(110, GRID_QUARTER));
    events.extend(drag(115, front([-2.0, 1.0]), front([-2.0, 0.25])));
    events.extend(make(130, LIFT));
    events.extend(left(150, TOUCH));
    events.extend(left(160, up([0.75, 1.5])));
    events.extend(make(165, BUTTON));
    events.extend(left(185, [87.0, 475.0]));
    // In its list of targets.
    events.extend(left(190, [65.0, 503.0]));
    let maps = project.maps_at(&[104, 210], events, "doors");
    let door = "entity door  name door-1  move \"0 0 2\"\n\
        box min 2 -1 0  max 2.5 1 2  texture concrete  entity door-1\n";
    assert!(maps[0].ends_with(door), "{}", maps[0]);
    let others = "entity lift  name lift-1  touch true\n\
        box min -3 -1 0  max -1 1 0.25  texture concrete  entity lift-1\n\
        entity button  name button-1  target door-1\n\
        box min 0.5 1 0  max 1 2 1  texture concrete  entity button-1\n";
    assert_eq!(maps[1], format!("{FLOOR}{others}{door}"));

    let mut end = |map: &str, moves: Value| {
        project.write_map(map);
        let input = json!({ "folder": "game", "map": "maps/test.map", "moves": moves });
        let played = project.run("run-game", input);
        let last = played["after"].as_array().unwrap().last().unwrap();
        [0, 1, 2].map(|axis| last["position"][axis].as_f64().unwrap())
    };
    // Players slide a little when they stop.
    let walk =
        |seconds: f32, facing: i32| json!({ "seconds": seconds, "forward": 0.5, "facing": facing });
    let stop = json!({ "seconds": 0.3 });
    let to_button = [walk(0.4, 90), stop.clone(), walk(0.2, 0), stop.clone()];
    let through = [walk(0.4, -90), stop.clone(), walk(0.8, 0), stop];
    let way = json!([to_button, through].concat());
    let [x, y, z] = end(&maps[1], way.clone());
    assert!(x > 2.5 && y.abs() < 1.0 && z == 0.0, "{x} {y} {z}");
    // Nothing else opens it.
    let [x, ..] = end(&maps[1].replace("  target door-1", ""), way);
    assert!(x < 2.0, "{x}");
    let [_, _, z] = end(&maps[1], json!([walk(0.5, 180), { "seconds": 2.5 }]));
    assert!(z > 3.0, "{z}");
}

/// The menu while several things are selected, and its first line.
const MAKE_OF_SEVERAL: [f32; 2] = [983.0, 40.0];
const FIRST_LINE: [f32; 2] = [983.0, 68.0];

#[test]
fn shapes_join_a_door_and_go_back_to_the_world() {
    let door = "entity door  name hall  # main\n";
    let left_half = "box min 1 0 0  max 2 0.5 2  texture metal";
    let right_half = "box min 2 0 0  max 3 0.5 2  texture metal";
    let text = format!("{FLOOR}{door}{left_half}  entity \"hall\"  # left\n{right_half} # right\n");
    let mut project = Project::with_map("join", &text);
    let mut events = left(5, TWO_D);
    events.extend(left(10, SELECT));
    events.extend(left(15, above([1.5, 0.25], false)));
    events.push((20, key(Key::Shift, true)));
    events.extend(left(21, above([2.5, 0.25], false)));
    events.push((25, key(Key::Shift, false)));
    events.extend(left(30, MAKE_OF_SEVERAL));
    events.extend(left(35, FIRST_LINE));
    // Now both belong to it, so there is nothing to add.
    events.extend(left(50, MAKE_OF_SEVERAL));
    events.extend(left(55, FIRST_LINE));
    let maps = project.maps_at(&[34, 49, 54, 70], events, "join");
    assert_eq!(maps[0], text);
    let both = text.replace("metal # right", "metal  entity hall # right");
    assert_eq!(maps[1], both);
    let world = format!("{FLOOR}{left_half}  # left\n{right_half} # right\n");
    assert_eq!(maps[3], world);
    let which = json!({ "folder": "game", "map": "maps/test.map" });
    project.run("undo-map", which.clone());
    assert_eq!(project.map(), both);
    project.run("undo-map", which);
    assert_eq!(project.map(), text);
}

#[test]
fn a_light_a_player_start_and_an_entity_are_changed_with_the_mouse() {
    const LIGHT: [u8; 3] = [255, 230, 120];
    const IN_3D: [usize; 4] = [240, 60, 750, 350];
    let text = format!(
        "{FLOOR}  light  at 3 1.0 2  color 255 200 100\tradius 4   # at 1 2 3\n\
         entity stop  name near  origin \"-3 -2 1\"\n\
         entity stop  name far  origin \"-2 1 1\"  # here\n"
    );
    let mut project = Project::with_map("marks", &text);
    let mut events = left(5, TWO_D);
    events.extend(left(10, SELECT));
    events.extend(left(20, above([-2.0, 1.0], false)));
    // It is selected in the list too, where a click puts it away.
    events.extend(select(30, 1));
    let (from, to) = (above([3.0, 1.0], false), above([2.1, 1.4], false));
    events.extend(drag(40, from, to));
    events.extend(press(60, Key::Delete));
    events.extend([
        (70, key(Key::Control, true)),
        (70, Event::Shortcut('Z')),
        (71, key(Key::Control, false)),
    ]);
    events.extend(left(80, above([0.0, 0.0], true)));
    events.extend(press(90, Key::Delete));

    let mut pictures = Vec::new();
    let mut maps = Vec::new();
    project.open(101, events, |project, frame, editor| {
        if [9, 19, 29, 39, 59, 69, 79, 89, 100].contains(&frame) {
            pictures.push(picture(editor));
            maps.push(project.map());
        }
        let refused = editor.refused().unwrap_or_default();
        assert_eq!(refused.contains("no spawn"), frame >= 90, "{refused}");
    });
    save_all(&pictures, "marks");
    assert_eq!(count(&pictures[0], IN_3D, LIGHT), 0);
    assert!(count(&pictures[1], IN_3D, LIGHT) > 10);
    let words = |i: usize| count(&pictures[i], PANEL, [200, 200, 200]);
    assert!(words(2) > words(3) + 50, "{} {}", words(2), words(3));
    // The colour of the light.
    assert!(count(&pictures[4], PANEL, [255, 200, 100]) > 100);
    let moved = text.replace("at 3 1.0 2  color", "at 2 1.5 2  color");
    let without: String = text
        .split_inclusive('\n')
        .filter(|l| !l.contains("light"))
        .collect();
    let expected = [
        &text, &text, &text, &text, &moved, &without, &moved, &moved, &moved,
    ];
    for (i, map) in maps.iter().enumerate() {
        assert_eq!(map, expected[i], "{i}");
    }
}

#[test]
fn a_texture_is_chosen_by_its_picture() {
    const PINK: [u8; 3] = [255, 0, 255];
    const GREEN: [u8; 3] = [0, 255, 0];
    const PANEL: [usize; 4] = [1050, 60, 1280, 680];
    const BLOCK: &str = "box min 3 -1 0  max 4 1 3  texture tiles";
    let mut project = Project::with_map("assets", &format!("{FLOOR}{BLOCK}\n"));
    let textures = project.workspace.join("game/textures");
    let write = |name: &str, [r, g, b]: [u8; 3]| {
        let (width, height) = (200, 100);
        let rgba = [r, g, b, 255].repeat(width as usize * height as usize);
        let image = Image {
            width,
            height,
            rgba,
        };
        save(&image, textures.join(name).to_str().unwrap());
    };
    // Far more than fit into the panel, and this one is at the end.
    for i in 0..300 {
        write(&format!("many-{i}.png"), GREEN);
    }
    write("zebra.png", PINK);

    let mut events = click(5, 596.0, 14.0, MouseButton::Left);
    events.extend(click(10, 590.0, 120.0, MouseButton::Left));
    events.extend(click(15, 700.0, 100.0, MouseButton::Left));
    events.extend(click(25, 1150.0, 100.0, MouseButton::Left));
    events.extend("ZEB".chars().map(|c| (30, Event::Typed(c))));
    events.extend(left(35, PAINT));
    events.extend(left(45, [1100.0, 150.0]));
    events.extend(left(50, WHOLE));
    events.extend(left(55, [640.0, 360.0]));
    let mut pictures = Vec::new();
    project.open(100, events, |project, frame, editor| {
        if [4, 24, 44, 69, 99].contains(&frame) {
            pictures.push(picture(editor));
        }
        match frame {
            54 => assert!(project.map().contains(BLOCK)),
            69 => assert!(project.map().contains(&BLOCK.replace("tiles", "zebra"))),
            70 => write("zebra.png", GREEN),
            // The clock of this window is faster than that of the files.
            71..99 if count(&picture(editor), PANEL, GREEN) == 0 => {
                std::thread::sleep(Duration::from_millis(200));
            }
            _ => {}
        }
    });
    save_all(&pictures, "assets");
    let pixels = |i: usize| {
        let picture: &Image = &pictures[i];
        [PINK, GREEN].map(|color| count(picture, PANEL, color))
    };
    // Each is 64 pixels wide and half as high.
    let one = 64 * 32;
    assert_eq!(pixels(0), [0, 0]);
    let [pink, green] = pixels(1);
    assert!(pink == 0 && green > 4 * one, "{green}");
    assert_eq!(pixels(2), [one, 0]);
    assert_eq!(pixels(3), [one, 0]);
    assert_eq!(pixels(4), [0, one]);
}
