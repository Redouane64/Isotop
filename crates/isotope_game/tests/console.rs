// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens the console in a running game, as a player does, also in an exported one.

use diagnostics::Messages;
use isotope_game::{Options, Shell};
use modules::Module;
use platform_api::{App, Event, Flow, Key, Window};
use render_api::Target;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const MODULES: &[&dyn Module] = &[
    &audio_silent::SilentModule,
    &render_soft::SoftModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &console::ConsoleModule,
];
const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture tiles";
const MENU: &str = "[[panels]]\n[[panels.parts]]\nkind = 'button'\ntext = 'On'\ndoes = 'close'\n[[panels.parts]]\nkind = 'setting'\ntext = 'Name'\nsetting = 'nickname'\n";

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Mouse {
    is_captured: bool,
}

impl Window for Mouse {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 320,
            height: 180,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, is_captured: bool) {
        self.is_captured = is_captured;
    }
}

struct Person {
    shell: Shell,
    window: Mouse,
    now: Duration,
    flow: Flow,
    _files: Temp,
}

impl Person {
    /// `settings` are more lines for `isotope.toml`.
    fn new(name: &str, settings: &str, is_exported: bool, modules: &[&dyn Module]) -> Self {
        let parent = format!("isotope-console-{name}-{}", std::process::id());
        let files = Temp(std::env::temp_dir().join(parent));
        fs::create_dir(&files.0).unwrap();
        let line = |text| project::Line::new(text).unwrap();
        let new = project::NewProject {
            folder: project::FolderName::new("game").unwrap(),
            name: line("Game"),
            author: line("Ada"),
            license: line("MIT"),
        };
        project::create(&files.0, &new).unwrap();
        let folder = files.0.join("game");
        for place in ["menus", "controls"] {
            fs::create_dir_all(folder.join(place)).unwrap();
        }
        fs::write(folder.join("maps/start.map"), MAP).unwrap();
        fs::write(folder.join("maps/other.map"), MAP).unwrap();
        fs::write(folder.join("menus/pause.toml"), MENU).unwrap();
        let controls = "[a]\nkeys = ['Backquote']\n[b]\nkeys = ['P']\nrequest = 'show console'\n\
            [c]\nkeys = ['L']\nrequest = 'show shapes lights'\n";
        fs::write(folder.join("controls/own.toml"), controls).unwrap();
        let file = folder.join("isotope.toml");
        let text = fs::read_to_string(&file).unwrap();
        fs::write(file, format!("{text}\n{settings}\n")).unwrap();
        fs::write(folder.join("settings.toml"), "[nickname]\nusual = ''\n").unwrap();
        let project = project::open(&folder, &["net_memory"]).unwrap();
        let options = Options {
            settings: settings::Settings::open(None, Some(&project)).unwrap(),
            maps: content::Maps {
                project: Some(project),
            },
            is_exported,
            is_trial: true,
            messages: Some(Messages::default()),
            ..Default::default()
        };
        let mut registry = modules::assemble(modules).unwrap();
        let mut person = Self {
            shell: Shell::new(&mut registry, options, |_| {}).unwrap(),
            window: Mouse::default(),
            now: Duration::ZERO,
            flow: Flow::Continue,
            _files: files,
        };
        person.shell.start(&mut person.window).unwrap();
        person.wait_for_map();
        person
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.now += Duration::from_millis(16);
            let flow = self.shell.frame(&mut self.window, self.now).unwrap();
            if flow == Flow::Exit {
                self.flow = flow;
            }
        }
    }

    fn wait_for_map(&mut self) {
        self.frames(2);
        while self.shell.client().placement().is_none() {
            std::thread::sleep(Duration::from_millis(1));
            self.frames(1);
        }
        self.frames(2);
    }

    fn press(&mut self, key: Key) {
        for pressed in [true, false] {
            // The key left of 1 types something too, and does so again while it is held.
            let typed = Event::Typed('`');
            let is_typing = (key, pressed) == (Key::Backquote, true);
            if is_typing {
                self.shell.event(&mut self.window, typed).unwrap();
            }
            let event = Event::Key { key, pressed };
            self.shell.event(&mut self.window, event).unwrap();
            if is_typing {
                self.frames(2);
                self.shell.event(&mut self.window, typed).unwrap();
            }
        }
        self.frames(2);
    }

    fn type_in(&mut self, line: &str) {
        for c in line.chars() {
            self.shell.event(&mut self.window, Event::Typed(c)).unwrap();
        }
        self.press(Key::Enter);
    }

    fn is_open(&self) -> bool {
        let console = self.shell.client().console();
        console.is_some_and(|console| console.is_open())
    }

    fn shows(&self, text: &str) -> bool {
        let console = self.shell.client().console().unwrap();
        console.texts().any(|shown| shown.contains(text))
    }

    /// The debugging views that are on.
    fn views(&self) -> String {
        let on = self.shell.client().views().filter(|(_, is_on)| *is_on);
        let on: Vec<_> = on.map(|(view, _)| view.name).collect();
        on.join(" ")
    }

    fn position(&self) -> glam::Vec3 {
        let session = self.shell.client().session().unwrap();
        session.player().unwrap().position
    }

    fn map(&self) -> &str {
        self.shell.client().session().unwrap().map_name().unwrap()
    }
}

#[test]
fn the_console_takes_the_keys_and_gives_them_back() {
    let mut person = Person::new("keys", "[play]\npause_menu = 'pause'", false, MODULES);
    assert!(person.window.is_captured);
    let w = |pressed| Event::Key {
        key: Key::Letter('W'),
        pressed,
    };
    // Held while the console opens.
    person.shell.event(&mut person.window, w(true)).unwrap();
    person.press(Key::Backquote);
    assert!(person.is_open() && !person.window.is_captured);
    person.frames(60);
    let place = person.position();
    person.shell.event(&mut person.window, w(false)).unwrap();
    person.press(Key::Letter('W'));
    person.type_in("status");
    assert!(
        person.shows("map: maps/start.map"),
        "the opening key typed nothing"
    );
    assert!(person.position().distance(place) < 0.01);
    person.press(Key::Escape);
    assert!(!person.is_open() && person.window.is_captured);
    assert!(
        !person.shell.client().has_menu(),
        "Escape only closed the console"
    );

    // Over a menu, too.
    person.press(Key::Escape);
    assert!(person.shell.client().has_menu());
    person.press(Key::Backquote);
    person.type_in("close");
    assert!(!person.shell.client().has_menu() && !person.window.is_captured);
    person.press(Key::Backquote);
    assert!(!person.is_open() && person.window.is_captured);
}

#[test]
fn a_keyboard_can_have_a_letter_on_the_key_of_the_console() {
    let mut person = Person::new("letter", "[play]\npause_menu = 'pause'", false, MODULES);
    let key = |pressed| Event::Key {
        key: Key::Backquote,
        pressed,
    };
    let press = |person: &mut Person, c| {
        for event in [Event::Typed(c), key(true), key(false)] {
            person.shell.event(&mut person.window, event).unwrap();
        }
        person.frames(2);
    };
    press(&mut person, 'ё');
    assert!(person.is_open());
    for c in "go-to 1".chars() {
        let typed = Event::Typed(c);
        person.shell.event(&mut person.window, typed).unwrap();
    }
    press(&mut person, '0');
    let line = |person: &Person| person.shell.client().console().unwrap().line().to_string();
    assert_eq!(line(&person), "go-to 10");
    press(&mut person, '`');
    assert!(!person.is_open());

    // A menu with a text field needs that letter, too.
    person.press(Key::Escape);
    person.press(Key::Down);
    press(&mut person, 'ё');
    assert!(!person.is_open());
    let settings = person.shell.client().settings();
    let nickname = settings::Value::Text("ё".into());
    assert_eq!(settings.value("nickname"), Some(nickname));
}

#[test]
fn commands_change_the_game() {
    let mut person = Person::new("run", "", false, MODULES);
    person.press(Key::Backquote);
    person.type_in("set mouse-sensitivity 7");
    let settings = person.shell.client().settings();
    assert_eq!(settings.number("mouse-sensitivity"), 7.0);
    person.type_in("set mouse-sensitivity 700");
    assert!(person.shows("the setting needs"));
    person.type_in("go-to 3 -4 0");
    person.frames(10);
    assert!(person.position().distance(glam::vec3(3.0, -4.0, 0.0)) < 0.1);
    assert!(person.shows("done"));
    person.type_in("go-to 3 -4 -0.5");
    person.frames(10);
    assert!(person.shows("nobody can stand there"));
    person.type_in("play maps/other.map");
    assert!(!person.is_open(), "it makes way for the map");
    person.wait_for_map();
    assert_eq!(person.map(), "maps/other.map");
    person.press(Key::Backquote);
    person.type_in("quit");
    assert_eq!(person.flow, Flow::Exit);
}

#[test]
fn a_bad_connection_can_be_simulated_while_playing() {
    let mut person = Person::new("network", "", false, MODULES);
    person.press(Key::Backquote);
    let frames_until_done = |person: &mut Person, cheat: &str| {
        person.type_in("clear");
        person.type_in(cheat);
        let waits = |person: &&mut Person| !person.shows("done");
        let mut frames = 0;
        while waits(&&mut *person) {
            person.frames(1);
            frames += 1;
            assert!(frames < 1000);
        }
        frames
    };
    assert!(frames_until_done(&mut person, "go-to 3 -4 0") < 10);
    person.type_in("simulate-network 800 0");
    assert!(person.shows("simulated: 800 ms there and back"));
    // Each has 16 ms.
    assert!(frames_until_done(&mut person, "go-to 2 -4 0") >= 45);

    // It stays in the next map, until the person ends it.
    person.type_in("play maps/other.map");
    person.wait_for_map();
    person.press(Key::Backquote);
    assert!(frames_until_done(&mut person, "go-to 3 -4 0") >= 45);
    person.type_in("simulate-network");
    assert!(person.shows("simulated: nothing"));
    assert!(frames_until_done(&mut person, "go-to 2 -4 0") < 10);
}

#[test]
fn shapes_are_shown_where_cheats_are_allowed() {
    let mut person = Person::new("shapes", "[play]\ncontrols = 'own'", false, MODULES);
    person.press(Key::Letter('L'));
    assert_eq!(person.views(), "lights");
    person.press(Key::Letter('P'));
    person.type_in("show-shapes collision");
    assert!(person.shows("shown: collision, lights"));
    person.type_in("show-shapes walls");
    assert!(person.shows("there is no view"));
    // They stay in the next map.
    person.type_in("play maps/other.map");
    person.wait_for_map();
    assert_eq!(person.views(), "collision lights");
    person.press(Key::Letter('L'));
    assert_eq!(person.views(), "collision");
    person.press(Key::Letter('P'));
    person.type_in("show-shapes");
    assert_eq!(person.views(), "");

    let settings = "[console]\n[play]\ncontrols = 'own'";
    let mut person = Person::new("no-shapes", settings, true, MODULES);
    person.press(Key::Letter('L'));
    person.press(Key::Letter('P'));
    person.type_in("show-shapes collision");
    assert!(person.shows("doesn't allow cheats"));
    assert_eq!(person.views(), "");
}

#[test]
fn a_game_chooses_its_own_key() {
    let mut person = Person::new("own-key", "[play]\ncontrols = 'own'", false, MODULES);
    person.press(Key::Backquote);
    assert!(!person.is_open());
    person.press(Key::Letter('P'));
    assert!(person.is_open());
    person.press(Key::Letter('P'));
    assert!(person.is_open(), "it is a letter now");
    person.press(Key::Backquote);
    assert!(!person.is_open());
}

#[test]
fn an_exported_game_has_no_console_unless_it_wants_one() {
    let own_key = "[play]\ncontrols = 'own'";
    let mut person = Person::new("none", own_key, true, MODULES);
    for key in [Key::Backquote, Key::Letter('P')] {
        person.press(key);
        assert!(person.shell.client().console().is_none());
    }
    person.type_in("quit");
    assert_eq!(person.flow, Flow::Continue);

    let chosen = "[console]\nmessages = false\ncommands = ['status', 'go-to']";
    let mut person = Person::new("limited", chosen, true, MODULES);
    person.press(Key::Backquote);
    let console = person.shell.client().console().unwrap();
    assert!(!console.has_messages());
    let names: Vec<&str> = console.commands().names().collect();
    assert_eq!(names, ["clear", "go-to", "help", "log", "status"]);
    person.type_in("quit");
    assert_eq!(person.flow, Flow::Continue);
    let place = person.position();
    person.type_in("go-to 3 -4 0");
    person.frames(10);
    assert!(person.shows("doesn't allow cheats"));
    assert_eq!(person.position(), place);

    let mut person = Person::new("cheats", "[console]\ncheats = true", true, MODULES);
    person.press(Key::Backquote);
    person.type_in("go-to 3 -4 0");
    person.frames(10);
    assert!(person.position().x > 2.9);
}

#[test]
fn a_program_can_leave_the_console_out() {
    let (_, without) = MODULES.split_last().unwrap();
    let mut person = Person::new("without", "", false, without);
    person.press(Key::Backquote);
    assert!(person.shell.client().console().is_none());
}
