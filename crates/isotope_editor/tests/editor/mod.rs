// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Uses the window without a screen, for every test of it.

#![allow(dead_code)] // Each test program uses only some of it.

use commands::{Call, Commands, Context};
use isotope_editor::agents::announce::{Announcement, find};
use isotope_editor::crashes::CrashReports;
use isotope_editor::window::Editor;
use mcp::client::Address;
use modules::{Module, Registry};
use platform_api::{
    App, AppResult, Event, Flow, Key, MouseButton, Platform, Window, WindowOptions,
};
use platform_test::{Interrupted, Scripted};
use render_api::Image;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MAP: &str = "isotope-map 1
ambient 90 90 90
spawn at 2 2 0  facing 90
box min 0 0 -0.2  max 8 8 0  texture ground
box min 0 8 0  max 8 8.2 3  texture wall
light at 4 4 3  color 255 255 255  brightness 1  radius 12
entity door  name hall  move \"0 0 2\"
box min 1 6 0  max 2 6.2 2  texture metal  entity hall
";

/// Where the bars at the top end, and the panels and the map begin.
pub const TOP: f32 = 93.0;
/// The middle of the row with what people can choose for a tool.
pub const OPTIONS: f32 = TOP - 45.0;
/// Where the map ends, if the bar at the bottom has only its last line.
const BOTTOM: f32 = 693.5;
/// The same if it also shows the result of a command, or warnings.
const BOTTOM_WITH_LINE: f32 = BOTTOM - 24.0;
/// Between two of the views, and between two panels.
const GAP: f32 = 2.0;

/// Where the list of entities begins, if the bar at the bottom has that line. The panel
/// Maps above it has 20 hundredths of the height.
pub const ENTITIES: f32 = TOP + GAP + 0.2 * (BOTTOM_WITH_LINE - TOP - GAP);

/// The width of everything without the gaps beside the map.
const ALL: f32 = 1280.0 - 2.0 * GAP;
/// Where the map begins and ends. The panels at the left have 18 hundredths of the width,
/// and Properties has 20.
pub const MAP_LEFT: f32 = 0.18 * ALL + GAP;
const MAP_RIGHT: f32 = 1280.0 - GAP - 0.2 * ALL;
/// The width of a 2D view.
const VIEW_WIDTH: f32 = (MAP_RIGHT - MAP_LEFT - GAP) / 2.0;

const HALFWAY: usize = ((TOP + BOTTOM_WITH_LINE) / 2.0) as usize;
/// What is surely inside of each view of the map, as left, top, right and bottom. With
/// the 2D views, the one in 3D is as large as the others.
pub const IN_3D: [usize; 4] = [240, TOP as usize + 6, 620, HALFWAY - 12];
pub const ABOVE: [usize; 4] = [636, IN_3D[1], 1016, IN_3D[3]];
pub const FRONT: [usize; 4] = [246, HALFWAY + 28, 620, 660];
pub const RIGHT: [usize; 4] = [636, FRONT[1], 1016, FRONT[3]];
/// What is surely inside of the panel Properties, below its tab.
pub const PROPERTIES: [usize; 4] = [1028, TOP as usize + 26, 1278, 665];

/// Of the part that no panel covers.
pub const MIDDLE: [f32; 2] = [627.0, 360.0];

pub struct Project {
    pub workspace: PathBuf,
    pub commands: Commands,
    pub context: Context,
    /// How often the window drew.
    pub drawn: u32,
    /// Whether the window says that something is not saved.
    pub is_unsaved: bool,
    /// What the window copied last.
    pub clipboard: Option<String>,
    /// What its window tells about, if anything.
    pub crashes: Option<CrashReports>,
    /// In these frames, something covers the window.
    pub covered: Option<Range<u32>>,
}

impl Project {
    pub fn new(test: &str) -> Self {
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
            is_unsaved: false,
            clipboard: None,
            crashes: None,
            covered: None,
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

    pub fn run(&mut self, command: &str, input: Value) -> Value {
        let call = Call {
            command,
            input,
            confirmed: false,
        };
        self.commands.run(&mut self.context, call).unwrap()
    }

    pub fn map(&self) -> String {
        fs::read_to_string(self.workspace.join("game/maps/test.map")).unwrap()
    }

    /// For `Editor::announce_in`.
    pub fn agents_folder(&self) -> PathBuf {
        self.workspace.join("agents")
    }

    /// The project that the window announces, and where agents reach it.
    pub fn announced(&self) -> Option<(String, Option<Address>)> {
        let mut found = find(&self.agents_folder());
        assert!(found.len() < 2, "{} announcements", found.len());
        let Announcement {
            project, address, ..
        } = found.pop()?;
        let workspace = self.workspace.canonicalize().unwrap();
        let name = project.strip_prefix(workspace).unwrap();
        Some((name.to_str().unwrap().into(), address))
    }

    /// A text of the project, such as `menus/main.toml`.
    pub fn write_file(&self, file: &str, text: &str) {
        let path = self.workspace.join("game").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn write_map(&self, text: &str) {
        fs::write(self.workspace.join("game/maps/test.map"), text).unwrap();
    }

    /// As an agent would, from outside the window.
    pub fn add(&mut self, line: &str) {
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
    pub fn open(
        &mut self,
        frames: u32,
        events: Vec<(u32, Event)>,
        at: impl FnMut(&mut Project, u32, &mut Editor),
    ) {
        self.open_with(Some("game"), frames, events, at);
    }

    pub fn open_with(
        &mut self,
        project: Option<&str>,
        frames: u32,
        events: Vec<(u32, Event)>,
        at: impl FnMut(&mut Project, u32, &mut Editor),
    ) {
        self.open_adding(&[], project, frames, events, at);
    }

    /// With more modules than the editor has.
    pub fn open_adding(
        &mut self,
        added: &[&dyn Module],
        project: Option<&str>,
        frames: u32,
        events: Vec<(u32, Event)>,
        at: impl FnMut(&mut Project, u32, &mut Editor),
    ) {
        let list = [isotope_editor::MODULES, added].concat();
        let registry = modules::assemble(&list).unwrap();
        self.open_in(registry, project, frames, events, at);
    }

    /// With what a test has added to the modules.
    pub fn open_in(
        &mut self,
        mut registry: Registry,
        project: Option<&str>,
        frames: u32,
        events: Vec<(u32, Event)>,
        at: impl FnMut(&mut Project, u32, &mut Editor),
    ) {
        let commands = isotope_editor::commands(&mut registry).unwrap();
        let workspace = self.workspace.clone();
        let project = project.map(String::from);
        let mut editor = Editor::open(&mut registry, commands, project, workspace).unwrap();
        editor.watch_places();
        if let Some(crashes) = self.crashes.clone() {
            editor.tell_about_crashes(crashes);
        }
        let unseen = self.covered.clone().into_iter().collect();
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
        let platform = Interrupted {
            script: platform,
            unseen,
            freezes: Vec::new(),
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
        self.editor.event(window, aim(&self.editor, event))
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        if !self.editor.is_loading() {
            self.project.is_unsaved = window.is_unsaved();
            self.project.clipboard = window.clipboard();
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

    fn unseen(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        (self.at)(self.project, self.frame, &mut self.editor);
        self.frame += 1;
        match self.editor.rest(now)?.is_zero() {
            true => self.editor.unseen(window, now),
            false => Ok(Flow::Continue),
        }
    }

    fn is_loading(&self) -> bool {
        self.editor.is_loading()
    }
}

pub fn picture(editor: &mut Editor) -> Image {
    editor.capture().unwrap().unwrap()
}

/// Lets agents connect, which starts in a thread of its own, by the clock of the wall. For
/// `at`, once the window was told to. The next frame shows it.
pub fn wait_for_agents(editor: &mut Editor, frame: u32) {
    let start = Instant::now();
    while editor.is_starting_agents() {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(1));
        editor.rest(Duration::from_millis(100) * frame).unwrap();
    }
}

/// Waits until the top right of the window says this about agents, by the clock of the wall.
pub fn wait_for_status(editor: &mut Editor, frame: u32, status: &str) {
    let start = Instant::now();
    while editor.agents() != status {
        let waited = start.elapsed();
        assert!(waited < Duration::from_secs(60), "{}", editor.agents());
        std::thread::sleep(Duration::from_millis(1));
        editor.rest(Duration::from_millis(100) * frame).unwrap();
    }
}

/// Where agents reach a window that announces itself in `folder`, and goes on meanwhile.
pub fn wait_for_address(folder: &Path) -> Address {
    let start = Instant::now();
    loop {
        if let Some(address) = find(folder).into_iter().find_map(|found| found.address) {
            return address;
        }
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Says where two pictures differ, without all of their pixels.
pub fn assert_same(a: &Image, b: &Image) {
    assert_same_from(0, a, b);
}

/// The same below a row.
pub fn assert_same_from(top: usize, a: &Image, b: &Image) {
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
pub fn difference(a: &Image, b: &Image) -> usize {
    let mut count = 0;
    for y in TOP as usize..600 {
        for x in 300..1020 {
            let i = (y * a.width as usize + x) * 4;
            let far = |c: usize| a.rgba[i + c].abs_diff(b.rgba[i + c]) > 12;
            count += usize::from((0..3).any(far));
        }
    }
    count
}

pub fn click(at: u32, x: f32, y: f32, button: MouseButton) -> Vec<(u32, Event)> {
    let press = |pressed| Event::MouseButton { button, pressed };
    vec![
        (at, Event::PointerMoved { x, y }),
        (at + 1, press(true)),
        (at + 2, press(false)),
    ]
}

pub fn key(key: Key, pressed: bool) -> Event {
    Event::Key { key, pressed }
}

/// Replaces what is in a field.
pub fn write(at: u32, [x, y]: [f32; 2], text: &'static str) -> Vec<(u32, Event)> {
    let mut events = click(at, x, y, MouseButton::Left);
    events.extend([
        (at + 3, key(Key::Control, true)),
        (at + 3, Event::Shortcut('A')),
        (at + 3, key(Key::Control, false)),
    ]);
    events.extend(text.chars().map(|c| (at + 4, Event::Typed(c))));
    events
}

pub fn press(at: u32, wanted: Key) -> Vec<(u32, Event)> {
    vec![(at, key(wanted, true)), (at, key(wanted, false))]
}

pub fn left(at: u32, [x, y]: [f32; 2]) -> Vec<(u32, Event)> {
    click(at, x, y, MouseButton::Left)
}

/// The rows of these places are above the window. The other number says which text is meant.
const NAMED: f32 = -1000.0;

thread_local! {
    static NAMES: RefCell<Vec<(&'static str, f32)>> = const { RefCell::new(Vec::new()) };
}

/// Stands for the place of a button, field or text, wherever that is once the pointer goes
/// there. For `left` and the like.
pub fn on(text: &'static str) -> [f32; 2] {
    beside(text, 0.0)
}

/// The same some pixels further right.
pub fn beside(text: &'static str, by: f32) -> [f32; 2] {
    NAMES.with_borrow_mut(|names| {
        names.push((text, by));
        [names.len() as f32 - 1.0, NAMED]
    })
}

/// Turns the places that `on` gave into real ones.
pub fn aim(editor: &Editor, event: Event) -> Event {
    let Event::PointerMoved { x, y: NAMED } = event else {
        return event;
    };
    let (text, by) = NAMES.with_borrow(|names| names[x as usize]);
    let [x, y] = editor.place_of(text).unwrap();
    Event::PointerMoved { x: x + by, y }
}

/// Seven frames that open a menu and click on something in it.
pub fn menu(at: u32, title: &'static str, entry: &'static str) -> Vec<(u32, Event)> {
    let mut events = left(at, on(title));
    // egui measures it in the frame of the click, and shows it in the next one.
    events.extend(left(at + 4, on(entry)));
    events
}

/// Opens the panel Files, in seven frames. It lists the files a bit later.
pub fn show_files(at: u32) -> Vec<(u32, Event)> {
    menu(at, "View", "Files")
}

/// Opens a file, such as `menus/main.toml`, in a tab by a click in that panel.
pub fn open_file(at: u32, file: &'static str) -> Vec<(u32, Event)> {
    left(at, on(file))
}

/// Six frames with the left button.
pub fn drag(at: u32, from: [f32; 2], to: [f32; 2]) -> Vec<(u32, Event)> {
    let mut events = left(at, from);
    let halfway = [0, 1].map(|i| (from[i] + to[i]) / 2.0);
    let release = events.pop().unwrap().1;
    for (i, [x, y]) in [halfway, to].into_iter().enumerate() {
        events.push((at + 2 + i as u32, Event::PointerMoved { x, y }));
    }
    events.push((at + 5, release));
    events
}

/// The height of a 2D view.
fn view_height(bottom: f32) -> f32 {
    (bottom - TOP - GAP) / 2.0
}

/// The pixel of a point in the view from above of a map that is 8 metres wide, 6 long and
/// around 0 0. `has_line` is whether the bar at the bottom has a line more than when the
/// view was first shown, which makes it smaller.
pub fn above([x, y]: [f32; 2], has_line: bool) -> [f32; 2] {
    let bottom = if has_line { BOTTOM_WITH_LINE } else { BOTTOM };
    let middle = TOP + view_height(bottom) / 2.0;
    let scale = 0.9 * (view_height(BOTTOM) / 6.0).min(VIEW_WIDTH / 8.0);
    [MAP_RIGHT - VIEW_WIDTH / 2.0 + x * scale, middle - y * scale]
}

/// The same in the view from the front, if the map goes from -0.5 to 0 in height, and with
/// that line.
pub fn front([x, z]: [f32; 2]) -> [f32; 2] {
    let height = view_height(BOTTOM_WITH_LINE);
    let middle = TOP + height + GAP + height / 2.0;
    let scale = 0.9 * VIEW_WIDTH / 8.0;
    let center = MAP_LEFT + VIEW_WIDTH / 2.0;
    [center + x * scale, middle - (z + 0.25) * scale]
}

/// The pixel of a point of `MAP` in the view from above. It has warnings.
pub fn above_map([x, y]: [f32; 2]) -> [f32; 2] {
    let height = view_height(BOTTOM_WITH_LINE);
    let scale = 0.9 * height / 8.2;
    let middle = TOP + height / 2.0;
    [
        MAP_RIGHT - VIEW_WIDTH / 2.0 + (x - 4.0) * scale,
        middle - (y - 4.1) * scale,
    ]
}

impl Project {
    pub fn with_map(test: &str, text: &str) -> Self {
        let project = Self::new(test);
        fs::write(project.workspace.join("game/maps/test.map"), text).unwrap();
        project
    }

    /// Plays the events, and returns the map before each of the frames, and at the end.
    pub fn maps_at(
        &mut self,
        frames: &[u32],
        events: Vec<(u32, Event)>,
        name: &str,
    ) -> Vec<String> {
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

pub fn save(image: &Image, path: &str) {
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&image.rgba).unwrap();
}
