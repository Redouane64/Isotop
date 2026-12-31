// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays `examples/menus` from its start menu to a saved game and back, with the
//! keyboard, the mouse or a controller alone, and sees that `examples/test-level` does it
//! another way. The files of the examples are the only ones that say how.

use controls::PlayerControls;
use game_start::{Options, Shell};
use modules::Module;
use platform_api::{App, AppResult, ControllerButton as Pad, Event, Flow, Key, MouseButton};
use platform_api::{Platform, Window, WindowOptions};
use platform_test::Scripted;
use project::ShortName;
use saves::Folder;
use settings::Settings;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// So large that menus have the scale 1.
const SIZE: [u32; 2] = [480, 270];
const FRAME: Duration = Duration::from_millis(16);

/// What a player keeps, gone after the test.
struct User(PathBuf);

impl User {
    fn new(name: &str) -> Self {
        let folder = format!("isotope-example-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    /// Starts the program, lets the person do this, and ends it.
    fn play(&self, example: &str, person: Person, frame_time: Duration) -> Played {
        let platform = Scripted {
            frame_time,
            frames: person.at + 1,
            events: person.events,
            scale: 1.0,
        };
        let modules: [&dyn Module; 15] = [
            &render_soft::SoftModule,
            &platform,
            &audio_silent::SilentModule,
            &net_memory::MemoryModule,
            &physics_classic::ClassicModule,
            &map_text::TextModule,
            &material_toml::MaterialModule,
            &texture_png::PngModule,
            &sound_wav::WavModule,
            &music_ogg::OggModule,
            &model_gltf::GltfModule,
            &mechanisms::MechanismsModule,
            &pushables::PushablesModule,
            &cameras::CamerasModule,
            &script_luau::LuauModule,
        ];
        let mut registry = modules::assemble(&modules).unwrap();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let project = project::open(&folder.join(example), &modules::names(&modules)).unwrap();
        let options = Options {
            saves: Some(Folder::for_project(&self.0, &project.settings.name)),
            settings: Settings::open(Some(&self.0), Some(&project)).unwrap(),
            maps: content::Maps {
                project: Some(project),
            },
            user_folder: Some(self.0.clone()),
            ..Options::default()
        };
        let mut program = Program {
            shell: Shell::new(&mut registry, options, |_| {}).unwrap(),
            looks: person.looks,
            frame_time,
            seen: BTreeMap::new(),
            has_quit: false,
        };
        let window = WindowOptions {
            title: String::new(),
            width: SIZE[0],
            height: SIZE[1],
            icon: None,
        };
        let platform: Box<dyn Platform> = registry.take().unwrap();
        platform.run(window, &mut program).unwrap();
        assert_eq!(program.shell.take_told(), None);
        Played {
            seen: program.seen,
            has_quit: program.has_quit,
        }
    }
}

impl Drop for User {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Program {
    shell: Shell,
    looks: Vec<(u32, &'static str)>,
    frame_time: Duration,
    seen: BTreeMap<&'static str, Seen>,
    has_quit: bool,
}

struct Played {
    seen: BTreeMap<&'static str, Seen>,
    has_quit: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Seen {
    has_menu: bool,
    is_paused: bool,
    /// `None` if no game runs.
    position: Option<[f32; 3]>,
    volume: f64,
    text_size: f64,
    forward: Vec<String>,
    saves: Vec<String>,
}

fn keys(controls: &PlayerControls, action: &str) -> Vec<String> {
    let action = controls.now().get(&ShortName::new(action).unwrap());
    let keys = action.unwrap().keys.iter();
    keys.map(|key| key.name().to_string()).collect()
}

impl App for Program {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.shell.start(window)
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.shell.event(window, event)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        let flow = self.shell.frame(window, now)?;
        self.has_quit = flow == Flow::Exit;
        let frame = now.div_duration_f64(self.frame_time).round() as u32;
        let look = self.looks.iter().find(|(at, _)| *at == frame);
        if let Some((_, name)) = look
            && !self.shell.is_loading()
        {
            let saves = self.shell.saves().into_iter();
            let saves = saves.map(|save| save.name.to_string()).collect();
            let client = self.shell.client();
            let player = client.session().and_then(|session| session.player());
            let seen = Seen {
                has_menu: client.has_menu(),
                is_paused: client.is_paused(),
                position: player.map(|player| player.position.to_array()),
                volume: client.settings().number("volume"),
                text_size: client.settings().number("text-size"),
                forward: keys(client.controls(), "forward"),
                saves,
            };
            self.seen.insert(name, seen);
        }
        Ok(flow)
    }

    fn is_loading(&self) -> bool {
        self.shell.is_loading()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Keyboard,
    Mouse,
    Controller,
}

/// Writes down what someone does, one thing after another.
struct Person {
    by: By,
    /// The frame in which the next thing happens.
    at: u32,
    events: Vec<(u32, Event)>,
    looks: Vec<(u32, &'static str)>,
}

impl Person {
    fn new(by: By) -> Self {
        Self {
            by,
            at: 5,
            events: Vec::new(),
            looks: Vec::new(),
        }
    }

    fn send(&mut self, event: Event) {
        self.events.push((self.at, event));
    }

    fn hold(&mut self, event: impl Fn(bool) -> Event, frames: u32) {
        self.send(event(true));
        self.at += frames;
        self.send(event(false));
        self.at += 3;
    }

    fn key(&mut self, key: Key) {
        self.hold(|pressed| Event::Key { key, pressed }, 1);
    }

    fn look(&mut self, name: &'static str) {
        self.looks.push((self.at, name));
        self.at += 1;
    }

    /// Goes this far down, or up, from where the focus is, or to where it can be seen,
    /// and chooses that.
    fn choose(&mut self, down: i32, [x, y]: [f32; 2]) {
        let (key, button) = match down {
            0.. => (Key::Down, Pad::Down),
            _ => (Key::Up, Pad::Up),
        };
        if self.by == By::Mouse {
            self.send(Event::PointerMoved { x, y });
            self.at += 1;
            return self.hold(mouse(MouseButton::Left), 1);
        }
        for _ in 0..down.unsigned_abs() {
            self.press(key, button);
        }
        self.press(Key::Enter, Pad::South);
    }

    fn press(&mut self, key: Key, button: Pad) {
        match self.by {
            By::Controller => self.hold(pad(button), 1),
            _ => self.key(key),
        }
    }

    /// `at` is where the button for it is.
    fn back(&mut self, at: [f32; 2]) {
        match self.by {
            By::Mouse => self.choose(0, at),
            _ => self.press(Key::Escape, Pad::East),
        }
    }

    fn scroll_down(&mut self) {
        self.send(Event::Scrolled {
            dx: 0.0,
            dy: -9000.0,
        });
        self.at += 2;
    }

    /// Holds the new key.
    fn walk(&mut self) {
        match self.by {
            By::Keyboard => {
                let key = Key::Letter('T');
                self.hold(|pressed| Event::Key { key, pressed }, 30);
            }
            By::Mouse => self.hold(mouse(MouseButton::Right), 30),
            By::Controller => self.hold(pad(Pad::North), 30),
        }
        self.at += 30;
    }
}

fn mouse(button: MouseButton) -> impl Fn(bool) -> Event {
    move |pressed| Event::MouseButton { button, pressed }
}

fn pad(button: Pad) -> impl Fn(bool) -> Event {
    move |pressed| Event::Controller { button, pressed }
}

#[test]
fn the_example_can_be_played_with_each_input_alone() {
    for by in [By::Keyboard, By::Mouse, By::Controller] {
        let user = User::new(&format!("{by:?}"));
        let mut person = Person::new(by);
        person.look("start menu");
        // Settings, controls, forward.
        person.choose(1, [80.0, 138.0]);
        person.choose(2, [240.0, 134.0]);
        person.choose(4, [100.0, 189.0]);
        let new_key = match by {
            By::Keyboard => {
                person.key(Key::Letter('T'));
                "T"
            }
            By::Mouse => {
                person.hold(mouse(MouseButton::Right), 1);
                // Escape is out of reach, so the wheel leads down to the action for it.
                person.scroll_down();
                person.choose(0, [100.0, 177.0]);
                person.hold(mouse(MouseButton::Middle), 1);
                // The names of its keys need two lines now.
                person.scroll_down();
                "mouse right"
            }
            By::Controller => {
                person.hold(pad(Pad::North), 1);
                "controller north"
            }
        };
        person.back([100.0, 243.0]);
        person.back([240.0, 233.0]);
        // New game.
        person.choose(-1, [80.0, 105.0]);
        person.at += 30;
        person.look("spawn");
        person.walk();
        person.look("walked");

        match by {
            By::Mouse => person.hold(mouse(MouseButton::Middle), 1),
            _ => person.press(Key::Escape, Pad::Start),
        }
        person.look("pause");
        // Settings, sound, volume. The keys pass over what can't be loaded yet.
        person.choose(2, [240.0, 183.0]);
        person.choose(0, [240.0, 68.0]);
        match by {
            By::Mouse => person.choose(0, [320.0, 84.0]),
            _ => person.press(Key::Left, Pad::Left),
        }
        person.back([240.0, 216.0]);
        person.back([240.0, 233.0]);
        // Save game, in the first place.
        person.choose(-1, [240.0, 117.0]);
        person.choose(0, [240.0, 100.0]);
        person.at += 5;
        person.back([240.0, 207.0]);
        person.look("saved");
        // Quit, and yes.
        person.choose(3, [240.0, 216.0]);
        person.choose(-1, [240.0, 142.0]);
        person.at += 5;
        person.look("start menu again");
        // Load game, and the only one there is.
        person.choose(2, [80.0, 138.0]);
        person.choose(0, [300.0, 117.0]);
        person.at += 30;
        person.look("loaded");
        let seen = user.play("menus", person, FRAME).seen;

        let start = &seen["start menu"];
        assert!(start.has_menu && start.position.is_none(), "{by:?}");
        assert_eq!((start.volume, &*start.forward[0]), (1.0, "W"), "{by:?}");
        let spawn = &seen["spawn"];
        assert!(!spawn.has_menu && spawn.position.is_some(), "{by:?}");
        assert!(spawn.forward.contains(&new_key.into()), "{spawn:?}");
        let walked = &seen["walked"];
        let [from, to] = [spawn, walked].map(|seen| seen.position.unwrap());
        assert!(to[0] > from[0] + 1.0, "{by:?}: {from:?} {to:?}");
        assert!(seen["pause"].is_paused && !walked.is_paused, "{by:?}");
        let saved = &seen["saved"];
        assert!(saved.is_paused && saved.volume < 1.0, "{by:?}: {saved:?}");
        assert_eq!(saved.saves, ["first"], "{by:?}");
        let again = &seen["start menu again"];
        assert!(again.has_menu && again.position.is_none(), "{by:?}");
        let loaded = &seen["loaded"];
        assert!(!loaded.has_menu, "{by:?}");
        assert_eq!(loaded.position, walked.position, "{by:?}");

        // The program starts once more, and the first button goes on.
        let mut person = Person::new(by);
        person.look("start menu");
        person.choose(0, [80.0, 72.0]);
        person.at += 30;
        person.look("loaded");
        let seen = user.play("menus", person, FRAME).seen;
        assert_eq!(seen["start menu"].position, None, "{by:?}");
        assert_eq!(seen["loaded"], *loaded, "{by:?}");
    }
}

#[test]
fn a_size_that_nobody_keeps_goes_back_by_itself() {
    let user = User::new("size");
    let mut person = Person::new(By::Keyboard);
    // Ten frames are a second.
    let second = 10;
    let larger = |person: &mut Person| person.key(Key::Right);
    // Settings, picture, the size of texts.
    let nowhere = [0.0, 0.0];
    person.choose(1, nowhere);
    person.choose(1, nowhere);
    person.key(Key::Down);
    larger(&mut person);
    person.look("tried");
    person.at += 13 * second;
    person.look("still tried");
    person.at += 2 * second;
    person.look("back");
    larger(&mut person);
    // The button to keep it is there meanwhile, below all others.
    person.choose(4, nowhere);
    person.at += 16 * second;
    person.look("kept");
    let seen = user.play("menus", person, Duration::from_millis(100)).seen;
    let size = |name| seen[name].text_size;
    assert!(size("tried") > 1.0);
    assert_eq!(size("still tried"), size("tried"));
    assert_eq!(size("back"), 1.0);
    assert_eq!(size("kept"), size("tried"));

    let mut person = Person::new(By::Keyboard);
    person.look("restart");
    let again = user.play("menus", person, FRAME).seen;
    assert_eq!(again["restart"].text_size, size("tried"));
}

#[test]
fn another_game_has_other_menus() {
    let user = User::new("level");
    let mut person = Person::new(By::Keyboard);
    person.look("start");
    person.key(Key::Function(5));
    person.key(Key::Escape);
    person.look("pause");
    // Quit, and yes.
    let nowhere = [0.0, 0.0];
    person.choose(3, nowhere);
    person.look("question");
    person.choose(-1, nowhere);
    let played = user.play("test-level", person, FRAME);
    let start = &played.seen["start"];
    assert!(!start.has_menu && start.position.is_some());
    assert!(played.seen["pause"].is_paused);
    assert_eq!(played.seen["pause"].saves, ["quick"]);
    assert!(played.seen.contains_key("question") && played.has_quit);
}
