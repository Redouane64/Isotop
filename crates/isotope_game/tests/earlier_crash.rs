// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player is told when the game crashed in an earlier run.

use isotope_game::{Options, Shell, UntoldCrash};
use modules::Module;
use platform_api::{App, ControllerButton, Event, Flow, Key, Window};
use render_api::Target;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use std::{fs, io};

const MODULES: &[&dyn Module] = &[
    &audio_silent::SilentModule,
    &render_soft::SoftModule,
    &net_memory::MemoryModule,
    &net_udp::UdpModule,
    &net_noise::NoiseModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &console::ConsoleModule,
];
const FRAME: Duration = Duration::from_millis(16);
const REPORT: &str = "isotope-game-crash-1.txt";
const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture tiles";
/// Enter would play at once.
const MENU: &str = "[[panels]]\nparts = [{ kind = 'button', text = 'Play', does = 'play' }]";

/// A project with one map and a menu. Gone after the test.
struct Temp(PathBuf);

impl Temp {
    /// `settings` are more lines for the start of `isotope.toml`.
    fn new(name: &str, settings: &str) -> Self {
        let parent = format!("isotope-earlier-crash-{name}-{}", std::process::id());
        let temp = Self(std::env::temp_dir().join(parent));
        fs::create_dir(&temp.0).unwrap();
        let line = |text| project::Line::new(text).unwrap();
        let new = project::NewProject {
            folder: project::FolderName::new("game").unwrap(),
            name: line("Game"),
            author: line("Ada"),
            license: line("MIT"),
        };
        project::create(&temp.0, &new).unwrap();
        let folder = temp.0.join("game");
        fs::create_dir_all(folder.join("menus")).unwrap();
        fs::write(folder.join("maps/start.map"), MAP).unwrap();
        fs::write(folder.join("menus/main.toml"), MENU).unwrap();
        let file = folder.join("isotope.toml");
        let text = fs::read_to_string(&file).unwrap();
        fs::write(file, format!("{settings}\n{text}")).unwrap();
        temp
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Small;

impl Window for Small {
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
    fn capture_mouse(&mut self, _: bool) {}
}

struct Person {
    shell: Shell,
    now: Duration,
    /// How often the folder was shown.
    shown: Rc<Cell<u32>>,
    _files: Temp,
}

impl Person {
    fn new(files: Temp, change: impl FnOnce(Options) -> Options) -> Self {
        let project = project::open(&files.0.join("game"), &modules::names(MODULES)).unwrap();
        let shown = Rc::new(Cell::new(0));
        let counted = shown.clone();
        let options = change(Options {
            maps: content::Maps {
                project: Some(project),
            },
            untold_crash: Some(UntoldCrash {
                report: REPORT.into(),
                show_folder: Box::new(move || {
                    counted.update(|count| count + 1);
                    Err(io::ErrorKind::NotFound.into())
                }),
            }),
            ..Options::default()
        });
        let mut registry = modules::assemble(MODULES).unwrap();
        let mut shell = Shell::new(&mut registry, options, |_| {}).unwrap();
        shell.start(&mut Small).unwrap();
        Self {
            shell,
            now: Duration::ZERO,
            shown,
            _files: files,
        }
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.now += FRAME;
            let flow = self.shell.frame(&mut Small, self.now).unwrap();
            assert_eq!(flow, Flow::Continue);
        }
    }

    fn event(&mut self, event: Event) {
        let flow = self.shell.event(&mut Small, event).unwrap();
        assert_eq!(flow, Flow::Continue);
    }

    fn press(&mut self, key: Key) {
        for pressed in [true, false] {
            self.event(Event::Key { key, pressed });
        }
        self.frames(1);
    }

    fn is_asked(&self) -> bool {
        let question = self.shell.question();
        question.is_some_and(|question| question.contains(REPORT))
    }

    fn is_playing(&self) -> bool {
        self.shell.client().session().is_some()
    }

    /// How many steps the world has made once the player sees it.
    fn first_steps(&mut self) -> u32 {
        while self.shell.client().placement().is_none() {
            std::thread::sleep(Duration::from_millis(1));
            self.frames(1);
        }
        self.shell.client().session().unwrap().last_command()
    }
}

#[test]
fn a_game_waits_until_the_player_has_answered() {
    let mut person = Person::new(Temp::new("waits", ""), |options| options);
    // It can still be meant for what was there before.
    for frames in [0, 1, 20] {
        person.frames(frames);
        person.press(Key::Enter);
        person.press(Key::Escape);
        assert!(person.is_asked());
    }
    person.press(Key::Backquote);
    person.frames(600);
    assert!(person.is_asked() && !person.is_playing());
    person.press(Key::Enter);
    assert!(!person.is_asked() && person.is_playing());
    assert_eq!(person.shown.get(), 1);
    // The world knows nothing of the ten seconds before.
    assert!(person.first_steps() < 100);
    person.frames(100);
    person.press(Key::Enter);
    assert!(!person.is_asked() && person.is_playing());
    assert_eq!(person.shown.get(), 1);
}

#[test]
fn the_question_lies_above_the_start_menu_also_for_a_controller() {
    for (name, button, shown) in [
        ("yes", ControllerButton::South, 1),
        ("no", ControllerButton::East, 0),
    ] {
        let files = Temp::new(name, "start_menu = 'main'");
        let mut person = Person::new(files, |options| options);
        person.frames(40);
        assert!(person.is_asked() && person.shell.client().has_menu());
        for pressed in [true, false] {
            person.event(Event::Controller { button, pressed });
        }
        person.frames(2);
        assert!(!person.is_asked() && !person.is_playing(), "{name}");
        assert_eq!(person.shown.get(), shown);
        // The menu is there as ever.
        person.press(Key::Enter);
        person.frames(2);
        assert!(person.is_playing() && !person.is_asked());
    }
}

#[test]
fn a_server_hears_nothing_before_the_answer() {
    let files = Temp::new("server", "start_menu = 'main'");
    let mut person = Person::new(files, |options| Options {
        connect: Some("127.0.0.1:9".into()),
        ..options
    });
    person.frames(40);
    assert!(person.is_asked() && !person.is_playing());
    person.press(Key::Escape);
    assert!(!person.is_asked() && person.is_playing());
    assert_eq!(person.shown.get(), 0);
}

#[test]
fn a_game_can_do_without_the_question_and_a_trial_has_none() {
    let silent = Temp::new("silent", "crash_question = false");
    let silent = Person::new(silent, |options| options);
    let trial = Person::new(Temp::new("trial", ""), |options| Options {
        is_trial: true,
        ..options
    });
    for person in [silent, trial] {
        assert!(!person.is_asked() && person.is_playing());
        assert_eq!(person.shown.get(), 0);
    }
}
