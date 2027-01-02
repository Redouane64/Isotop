// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The menus of a project in the running game: opening them, using them with the mouse,
//! the keyboard or a controller alone, and what the game does meanwhile.

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use audio_api::*;
use game_client::{Client, Notice};
use game_start::{Games, Options, prepare};
use glam::Vec3;
use modules::{Info, Module, RegisterError, Registry};
use platform_api::WindowOptions;
use platform_api::{App, ControllerButton, Event, Flow, Key, MouseButton, Platform, Window};
use platform_test::Scripted;
use project::ShortName;
use render_api::{Image, Target};

const FRAME: Duration = Duration::from_millis(16);
/// So large that menus have the scale 1.
const SIZE: [u32; 2] = [480, 270];

const MAIN: &str = "[background]
color = '#200000'
[[panels]]
at = 'top left'
[[panels.parts]]
kind = 'button'
text = 'Play'
does = ['play', 'open options']
[[panels.parts]]
kind = 'button'
text = 'Options'
does = 'open options'
[[panels.parts]]
kind = 'button'
text = 'Close'
does = 'close'
";
const OPTIONS: &str = "music = 'calm'
sounds = { move = 'tick' }
[background]
color = '#002000'
[[panels]]
at = 'top left'
margin = [0, 0]
width = 400
padding = 0
gap = 0
[[panels.parts]]
kind = 'setting'
text = 'Volume'
setting = 'volume'
style.size = 20
[[panels.parts]]
kind = 'key'
action = 'jump'
style.size = 20
[[panels.parts]]
kind = 'setting'
text = 'Full screen'
setting = 'full-screen'
[[panels.parts]]
kind = 'button'
text = 'Usual'
does = ['save now', 'reset settings', 'reset controls', 'back']
[[panels.parts]]
kind = 'picture'
picture = 'bricks'
";
const PAUSE: &str = "pauses = true
[background]
color = '#000020'
[[panels]]
at = 'top left'
[[panels.parts]]
kind = 'button'
text = 'Go on'
does = 'close'
[[panels.parts]]
kind = 'button'
text = 'Jump'
does = ['press jump', 'close']
[[panels.parts]]
kind = 'button'
text = 'Leave'
does = ['leave', 'open main']
";
/// It doesn't pause.
const MAP_MENU: &str = "[background]\ncolor = '#202000'\n[[panels]]\nat = 'top left'
parts = [{ kind = 'button', text = 'Back', does = 'back' }]";
const LOADING: &str =
    "[background]\ncolor = '#002020'\n[[panels]]\nparts = [{ kind = 'progress' }]";
const CHOICES: &str = "[play]\npause_menu = 'pause'
loading_menu = 'loading'\n[maps.'maps/other.map']\npause_menu = 'other'\n";
const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture tiles";

/// A project, and a folder for what the player chooses. Both are gone after the test.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let parent = format!("isotope-menus-{name}-{}", std::process::id());
        let parent = std::env::temp_dir().join(parent);
        fs::create_dir(&parent).unwrap();
        let line = |text| project::Line::new(text).unwrap();
        let new = project::NewProject {
            folder: project::FolderName::new("game").unwrap(),
            name: line("Game"),
            author: line("Ada"),
            license: line("MIT"),
        };
        project::create(&parent, &new).unwrap();
        let temp = Self(parent);
        for map in ["start", "other"] {
            temp.write(&format!("maps/{map}.map"), MAP);
        }
        temp
    }

    /// With all menus.
    fn with_menus(name: &str) -> Self {
        let temp = Self::new(name);
        let settings = temp.0.join("game/isotope.toml");
        let text = fs::read_to_string(&settings).unwrap();
        // The start menu has to come before the first table.
        let text = format!("start_menu = 'main'\n{text}\n{CHOICES}");
        fs::write(settings, text).unwrap();
        for (name, file) in [
            ("main", MAIN),
            ("options", OPTIONS),
            ("pause", PAUSE),
            ("other", MAP_MENU),
            ("loading", LOADING),
        ] {
            temp.write(&format!("menus/{name}.toml"), file);
        }
        temp
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join("game").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn options(&self) -> Options {
        let project = project::open(&self.0.join("game"), &["net_memory"]).unwrap();
        let maps = content::Maps {
            project: Some(project),
        };
        let user = self.0.join("user");
        Options {
            settings: settings::Settings::open(Some(&user), maps.project.as_ref()).unwrap(),
            maps,
            user_folder: Some(user),
            ..Options::default()
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

thread_local! {
    /// What was played, stopped and held. Each test has its own.
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn heard() -> Vec<String> {
    HEARD.take()
}

fn note(text: String) {
    HEARD.with_borrow_mut(|heard| heard.push(text));
}

/// Writes down what menus play, and knows music in files that end with `none`.
struct Ears(u64);

impl Module for Ears {
    fn info(&self) -> Info {
        Info {
            name: "ears",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let formats = registry.slot::<MusicFormats>();
        formats.0.push(MusicFormat {
            ending: "none",
            open: |_| Ok(Box::new(Nothing)),
        });
        registry.provide::<Box<dyn Audio>>(Box::new(Ears(0)))
    }
}

struct Nothing;

impl Stream for Nothing {
    fn rate(&self) -> u32 {
        48_000
    }
    fn read(&mut self, _: &mut Vec<[i16; 2]>) {}
    fn rewind(&mut self) {}
}

impl Audio for Ears {
    fn create_sound(&mut self, _: &SoundData) -> Result<SoundId, AudioError> {
        Ok(SoundId(1))
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        self.0 += 1;
        note(format!("play {:?}", play.group));
        Ok(PlayingId(self.0))
    }
    fn stop(&mut self, id: PlayingId) {
        note(format!("stop {}", id.0));
    }
    fn is_playing(&self, _: PlayingId) -> bool {
        true
    }
    fn move_to(&mut self, _: PlayingId, _: Vec3) {}
    fn muffle(&mut self, _: PlayingId, _: f32) {}
    fn change_volume(&mut self, _: PlayingId, _: f32) {}
    fn hold(&mut self, id: PlayingId, is_held: bool) {
        note(format!("hold {} {is_held}", id.0));
    }
    fn play_stream(
        &mut self,
        _: Box<dyn Stream>,
        _: Group,
        _: bool,
    ) -> Result<PlayingId, AudioError> {
        self.0 += 1;
        note(format!("music {}", self.0));
        Ok(PlayingId(self.0))
    }
    fn set_listener(&mut self, _: Listener) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

#[derive(Default)]
struct Screen {
    is_captured: bool,
    is_full: bool,
}

impl Window for Screen {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: SIZE[0],
            height: SIZE[1],
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, captured: bool) {
        self.is_captured = captured;
    }
    fn set_full_screen(&mut self, is_on: bool) {
        self.is_full = is_on;
    }
    fn is_full_screen(&self) -> bool {
        self.is_full
    }
}

/// Someone at the running game, and the program around it.
struct Person {
    client: Client,
    games: Games,
    window: Screen,
    now: Duration,
}

const MODULES: &[&dyn Module] = &[
    &Ears(0),
    &render_soft::SoftModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
];

impl Person {
    fn new(temp: &Temp) -> Self {
        Self::with(temp.options())
    }

    fn with(options: Options) -> Self {
        let mut registry = modules::assemble(MODULES).unwrap();
        let (client, games) = prepare(&mut registry, options, |_| {}).unwrap();
        let mut person = Self {
            client,
            games,
            window: Screen::default(),
            now: Duration::ZERO,
        };
        person.client.start(&mut person.window).unwrap();
        person
    }

    fn play(&mut self, map: Option<&str>) {
        self.games.play(&mut self.client, map, None).unwrap();
        self.wait_for_the_map();
    }

    fn wait_for_the_map(&mut self) {
        for _ in 0..2000 {
            self.frame();
            if self.client.placement().is_some() {
                return self.frames(20);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the map did not load");
    }

    fn frame(&mut self) {
        self.now += FRAME;
        let flow = self.client.frame(&mut self.window, self.now).unwrap();
        assert_eq!(flow, Flow::Continue);
    }

    fn frames(&mut self, count: u32) {
        (0..count).for_each(|_| self.frame());
    }

    fn send(&mut self, event: Event) {
        self.client.event(&mut self.window, event).unwrap();
    }

    fn hold(&mut self, key: Key, pressed: bool) {
        self.send(Event::Key { key, pressed });
    }

    /// Presses and releases, and then there are frames to see what follows.
    fn key(&mut self, key: Key) {
        self.hold(key, true);
        self.hold(key, false);
        self.frames(2);
    }

    fn controller(&mut self, button: ControllerButton) {
        for pressed in [true, false] {
            self.send(Event::Controller { button, pressed });
        }
        self.frames(2);
    }

    fn click(&mut self, x: f32, y: f32) {
        self.send(Event::PointerMoved { x, y });
        self.frame();
        for pressed in [true, false] {
            let button = MouseButton::Left;
            self.send(Event::MouseButton { button, pressed });
            self.frame();
        }
        self.frame();
    }

    fn picture(&mut self) -> Image {
        self.client.capture().unwrap().unwrap()
    }

    /// The color of the corner at the bottom right, which tells the menus apart.
    fn color(&mut self) -> [u8; 3] {
        let end = self.picture().rgba;
        let [.., r, g, b, _] = end[..] else {
            panic!("no picture")
        };
        [r, g, b]
    }

    fn position(&self) -> Vec3 {
        let session = self.client.session().unwrap();
        session.player().unwrap().position
    }

    fn requests(&mut self) -> Vec<String> {
        let requests = self.client.take_requests();
        requests.iter().map(ToString::to_string).collect()
    }

    fn jump_keys(&self) -> Vec<String> {
        let jump = ShortName::new("jump").unwrap();
        let controls = self.client.controls().now();
        let keys = controls.get(&jump).unwrap().keys.iter();
        keys.map(|key| key.name().to_string()).collect()
    }

    fn volume(&self) -> f64 {
        self.client.settings().number("volume")
    }
}

const RED: [u8; 3] = [0x20, 0, 0];
const GREEN: [u8; 3] = [0, 0x20, 0];
const BLUE: [u8; 3] = [0, 0, 0x20];
const YELLOW: [u8; 3] = [0x20, 0x20, 0];

#[test]
fn a_game_starts_from_its_menu_and_returns_to_it() {
    let temp = Temp::with_menus("start");
    let mut person = Person::new(&temp);
    assert!(person.client.open_start_menu());
    // What comes before the first frame counts as well.
    person.hold(Key::Down, true);
    person.hold(Key::Down, false);
    person.hold(Key::Enter, true);
    person.frames(3);
    assert_eq!(person.color(), GREEN);
    assert!(person.requests().is_empty());

    // Back, but not into nothing.
    for _ in 0..3 {
        person.key(Key::Escape);
        assert_eq!(person.color(), RED);
    }
    person.key(Key::Up);
    person.key(Key::Up);
    person.key(Key::Enter);
    assert_eq!(person.requests(), ["play"]);
    assert_eq!(person.color(), RED, "the rest waits for the program");
    assert!(!person.window.is_captured);
    person.games.play(&mut person.client, None, None).unwrap();
    person.frame();
    assert_eq!(person.color(), GREEN, "it was asked for after `play`");
    person.wait_for_the_map();
    // The map has replaced it.
    assert!(person.window.is_captured, "without a click");
    assert!(![RED, GREEN, BLUE].contains(&person.color()));

    person.key(Key::Escape);
    assert_eq!(person.color(), BLUE);
    assert!(!person.window.is_captured);
    person.key(Key::Down);
    person.key(Key::Down);
    person.key(Key::Enter);
    assert_eq!(person.requests(), ["leave"]);
    person.client.leave();
    person.frame();
    assert_eq!(person.color(), RED);
    person.key(Key::Escape);
    assert_eq!(person.color(), RED);
}

#[test]
fn the_world_stands_still_and_goes_on_without_a_jump() {
    let temp = Temp::with_menus("pause");
    let mut after = Vec::new();
    for pause in [false, true] {
        let mut person = Person::new(&temp);
        person.play(None);
        assert!(person.window.is_captured);
        person.hold(Key::Letter('W'), true);
        person.hold(Key::Space, true);
        person.frames(8);
        let high = person.position();
        assert!(high.z > 0.2, "in the air: {high}");
        if pause {
            person.hold(Key::Escape, true);
            let last = person.client.session().unwrap().last_command();
            person.frames(30);
            assert!(person.client.is_paused());
            assert_eq!(person.position(), high);
            assert_eq!(person.client.session().unwrap().last_command(), last);
            // Longer than any server waits for a player.
            person.now += Duration::from_secs(60);
            person.frame();
            assert_eq!(person.position(), high);
            person.hold(Key::Escape, true);
            person.frame();
            assert!(!person.client.is_paused());
            assert!(person.window.is_captured);
            assert_eq!(person.position(), high);
        } else {
            // A menu lets go of all keys.
            person.hold(Key::Letter('W'), false);
            person.hold(Key::Space, false);
        }
        let mut way = Vec::new();
        for _ in 0..100 {
            person.frame();
            way.push(person.position());
        }
        after.push(way);
    }
    let [plain, paused] = &after[..] else {
        unreachable!()
    };
    assert_eq!(plain, paused);
    assert!(plain.last().unwrap().z < 0.01, "it has landed");
}

#[test]
fn nothing_reaches_the_game_while_a_menu_is_open() {
    let temp = Temp::with_menus("behind");
    let mut person = Person::new(&temp);
    person.play(Some("maps/other.map"));
    person.key(Key::Escape);
    // This map has a menu of its own, and time goes on behind it.
    assert_eq!(person.color(), YELLOW);
    assert!(!person.client.is_paused());
    let look = person.client.placement().unwrap().yaw;
    let command = person.client.session().unwrap().last_command();
    person.hold(Key::Letter('W'), true);
    person.send(Event::MouseMoved { dx: 90.0, dy: 9.0 });
    person.frames(30);
    assert_eq!(person.position(), Vec3::ZERO);
    assert_eq!(person.client.placement().unwrap().yaw, look);
    assert!(person.client.session().unwrap().last_command() > command);
    // `back` from the first one leads into the game.
    person.key(Key::Enter);
    person.frames(30);
    assert!(person.window.is_captured);
    assert_eq!(person.position(), Vec3::ZERO);

    // A button can press a key of the game, which then goes on.
    person.play(None);
    person.key(Key::Escape);
    person.key(Key::Down);
    person.key(Key::Enter);
    person.frames(6);
    assert!(person.position().z > 0.1);
}

#[test]
fn the_held_key_that_opens_a_menu_types_nothing_there() {
    let temp = Temp::with_menus("opener");
    temp.write(
        "menus/write.toml",
        "[[panels]]\nparts = [{ kind = 'setting', text = 'Name', setting = 'player-name' }]",
    );
    let open = "[write]\nkeys = ['T']\nrequest = 'open write'";
    temp.write("controls/usual.toml", open);
    let settings = fs::read_to_string(temp.0.join("game/isotope.toml")).unwrap();
    let settings = settings.replace("[play]", "[play]\ncontrols = 'usual'");
    temp.write("isotope.toml", &settings);
    let mut person = Person::new(&temp);
    person.play(None);
    let name = |person: &Person| person.client.settings().text("player-name");
    // The system repeats only what is typed.
    person.send(Event::Typed('t'));
    person.hold(Key::Letter('T'), true);
    for _ in 0..3 {
        person.send(Event::Typed('t'));
        person.frame();
    }
    assert!(person.client.has_menu());
    assert_eq!(name(&person), "");
    // Who writes fast presses the next key before this one is up.
    person.send(Event::Typed('o'));
    person.hold(Key::Letter('O'), true);
    person.hold(Key::Letter('T'), false);
    person.hold(Key::Letter('O'), false);
    person.send(Event::Typed('t'));
    person.hold(Key::Letter('T'), true);
    person.send(Event::Typed('t'));
    person.frames(2);
    assert_eq!(name(&person), "ott");
}

/// Where the parts of `OPTIONS` are.
const VOLUME: [f32; 2] = [390.0, 15.0];
const JUMP: [f32; 2] = [100.0, 52.0];

#[test]
fn keys_and_settings_change_with_the_mouse_the_keyboard_or_a_controller_alone() {
    let temp = Temp::with_menus("changes");
    for by in ["mouse", "keyboard", "controller"] {
        let mut person = Person::new(&temp);
        person.client.reset_controls();
        person.client.settings_mut().reset("volume").unwrap();
        person.client.open_start_menu();
        person.client.ask("open options".parse().unwrap());
        person.frames(2);
        assert_eq!((person.volume(), person.color()), (1.0, GREEN));
        let usual = person.jump_keys();
        match by {
            "mouse" => {
                // In the left half of the slider.
                person.click(VOLUME[0] - 140.0, VOLUME[1]);
                person.click(JUMP[0], JUMP[1]);
                assert_eq!(person.jump_keys(), usual, "it waits");
                person.send(Event::MouseButton {
                    button: MouseButton::Right,
                    pressed: true,
                });
                assert_eq!(person.jump_keys()[0], "mouse right");
            }
            "keyboard" => {
                person.key(Key::Left);
                person.key(Key::Down);
                person.key(Key::Enter);
                // Escape means no other key, and stays in the menu.
                person.key(Key::Escape);
                person.key(Key::Letter('J'));
                assert_eq!((person.jump_keys(), person.color()), (usual, GREEN));
                person.key(Key::Enter);
                // It moves no focus.
                person.key(Key::Up);
                assert_eq!(person.jump_keys()[0], "Up");
                person.key(Key::Enter);
                person.key(Key::Letter('J'));
                assert_eq!(person.jump_keys()[0], "J");
            }
            _ => {
                person.controller(ControllerButton::Left);
                person.controller(ControllerButton::Down);
                person.controller(ControllerButton::South);
                person.controller(ControllerButton::East);
                assert!(person.jump_keys().contains(&"controller east".into()));
                assert_eq!(person.color(), GREEN);
                person.controller(ControllerButton::East);
                assert_eq!(person.color(), RED, "now it goes back again");
            }
        }
        assert!(person.volume() < 1.0, "{by}");
    }
}

#[test]
fn what_is_tried_out_goes_back_and_the_usual_values_return() {
    let temp = Temp::with_menus("usual");
    let mut person = Person::new(&temp);
    let set = |person: &mut Person, name: &str, value| {
        person.client.settings_mut().set(name, value).unwrap();
    };
    set(&mut person, "field-of-view", settings::Value::Number(80.0));
    person.client.open_start_menu();
    person.client.ask("open options".parse().unwrap());
    person.frames(2);
    person.key(Key::Left);
    person.key(Key::Down);
    person.key(Key::Down);
    let before = person.picture().rgba;
    person.key(Key::Enter);
    assert!(person.window.is_full);
    assert!(person.picture().rgba != before, "the box is filled");
    person.now += Duration::from_secs(16);
    person.frames(2);
    assert!(!person.window.is_full);
    assert!(person.picture().rgba == before, "and empty again");
    person.key(Key::Enter);
    person.client.ask("keep settings".parse().unwrap());
    person.now += Duration::from_secs(16);
    person.frames(2);
    assert!(person.window.is_full);

    person.key(Key::Down);
    person.key(Key::Enter);
    assert!(person.volume() < 1.0, "the program has to save first");
    assert_eq!(person.requests(), ["save now"]);
    person.frames(2);
    assert_eq!(person.volume(), 1.0);
    assert!(!person.window.is_full);
    assert_eq!(person.color(), RED);
    // No menu shows this one, so nobody could change it back.
    assert_eq!(person.client.settings().number("field-of-view"), 80.0);
}

#[test]
fn a_held_arrow_moves_a_slider_further() {
    let temp = Temp::with_menus("held");
    let mut person = Person::new(&temp);
    person.client.open_start_menu();
    person.client.ask("open options".parse().unwrap());
    person.frames(2);
    person.hold(Key::Left, true);
    person.frames(10);
    let once = person.volume();
    assert!(once < 1.0);
    person.frames(60);
    let far = person.volume();
    assert!(far < once - 0.2, "{far}");
    person.hold(Key::Left, false);
    person.frames(60);
    assert_eq!(person.volume(), far);
}

#[test]
fn a_menu_can_be_heard_and_the_game_is_silent_meanwhile() {
    let temp = Temp::with_menus("sounds");
    temp.write(
        "maps/start.map",
        &format!("{MAP}\nentity music name m track theme on true"),
    );
    temp.write("music/theme.none", "");
    temp.write("music/calm.none", "");
    let mut registry = modules::assemble(&[MODULES, &[&mechanisms::MechanismsModule]].concat());
    let registry = registry.as_mut().unwrap();
    let (client, games) = prepare(registry, temp.options(), |_| {}).unwrap();
    let (window, now) = (Screen::default(), Duration::ZERO);
    let mut person = Person {
        client,
        games,
        window,
        now,
    };
    person.client.start(&mut person.window).unwrap();
    person.play(None);
    assert_eq!(heard(), ["music 1"]);
    person.key(Key::Escape);
    assert_eq!(heard(), ["hold 1 true"]);
    person.client.ask("open options".parse().unwrap());
    person.frames(2);
    assert_eq!(heard(), ["music 2"]);
    person.key(Key::Down);
    assert_eq!(heard(), ["play Interface"]);
    person.client.ask("close".parse().unwrap());
    person.frames(2);
    assert_eq!(heard(), ["stop 2", "hold 1 false"]);
}

#[test]
fn saved_games_have_pictures_and_messages_lie_above() {
    let temp = Temp::with_menus("told");
    let main = "[[panels]]\nparts = [{ kind = 'saves', does = 'load' }]";
    temp.write("menus/main.toml", main);
    let mut person = Person::new(&temp);
    person.client.open_start_menu();
    let name = ShortName::new("quick").unwrap();
    person.client.set_saves(vec![menus::Save {
        name: name.clone(),
        label: "Quick".into(),
        time: "today".into(),
        map: "Start".into(),
        picture: None,
    }]);
    let purple = Image {
        width: 16,
        height: 9,
        rgba: [200, 0, 200, 255].repeat(16 * 9),
    };
    person.client.set_save_picture(name, purple);
    person.frames(2);
    let pixels = person.picture().rgba;
    let (pixels, _) = pixels.as_chunks();
    assert!(pixels.contains(&[200, 0, 200, 255]));

    let quiet = person.picture().rgba;
    person.client.tell("the saved game is damaged");
    person.frame();
    assert!(person.picture().rgba != quiet);
    person.now += Duration::from_secs(5);
    person.frame();
    assert!(person.picture().rgba != quiet);
    person.now += Duration::from_secs(2);
    person.frames(2);
    assert!(person.picture().rgba == quiet);
    person.client.tell("again");
    person.frame();
    person.key(Key::Shift);
    assert!(person.picture().rgba == quiet);
    person.key(Key::Enter);
    assert_eq!(person.requests(), ["load quick"]);
}

#[test]
fn a_broken_menu_is_left_out_and_a_repaired_one_opens() {
    let temp = Temp::with_menus("broken");
    temp.write("menus/pause.toml", "pauses = maybe");
    temp.write("menus/main.toml", "[[panels");
    let mut person = Person::new(&temp);
    assert!(!person.client.open_start_menu());
    person.play(None);
    person.key(Key::Escape);
    assert!(!person.window.is_captured, "it still frees the mouse");
    assert_ne!(person.color(), BLUE);
    temp.write("menus/pause.toml", PAUSE);
    person.key(Key::Escape);
    assert_eq!(person.color(), BLUE);
}

#[test]
fn without_menus_everything_is_as_before() {
    let temp = Temp::new("none");
    let mut person = Person::new(&temp);
    assert!(!person.client.open_start_menu());
    person.play(None);
    assert!(!person.window.is_captured, "it needs a click");
    let click = Event::MouseButton {
        button: MouseButton::Left,
        pressed: true,
    };
    person.send(click);
    assert!(person.window.is_captured);
    person.hold(Key::Letter('W'), true);
    person.key(Key::Escape);
    assert!(!person.window.is_captured);
    let before = person.position();
    person.frames(20);
    assert!(person.position().x > before.x, "and the game goes on");
}

/// The whole program on the platform for scripts, where the clock waits for the map.
#[test]
fn a_script_of_events_can_use_menus() {
    let temp = Temp::with_menus("script");
    let press = |at, key| [true, false].map(|pressed| (at, Event::Key { key, pressed }));
    let mut events = press(30, Key::Escape).to_vec();
    events.extend(press(40, Key::Down));
    events.extend(press(41, Key::Enter));
    let platform = Scripted {
        frame_time: FRAME,
        frames: 50,
        events,
        scale: 1.0,
    };
    let modules = [MODULES, &[&platform]].concat();
    let mut registry = modules::assemble(&modules).unwrap();
    let (mut client, games) = prepare(&mut registry, temp.options(), |_| {}).unwrap();
    games.first(&mut client).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: SIZE[0],
        height: SIZE[1],
        icon: None,
    };
    platform.run(window, &mut client).unwrap();
    let player = client.session().unwrap().player().unwrap();
    assert!(player.position.z > 0.1, "the menu made it jump");
}

#[test]
fn text_is_copied_from_one_setting_into_another() {
    let temp = Temp::with_menus("copy");
    let setting = |name| format!("[{name}]\nusual = ''\n");
    temp.write("settings.toml", &["one", "two"].map(setting).concat());
    let part = |name| format!("{{ kind = 'setting', text = 'Name', setting = '{name}' }}");
    let parts = ["one", "two"].map(part).join(", ");
    let menu = format!("[[panels]]\nat = 'top left'\nparts = [{parts}]");
    temp.write("menus/pause.toml", &menu);
    let press = |at, key| [true, false].map(|pressed| (at, Event::Key { key, pressed }));
    let mut events = press(30, Key::Escape).to_vec();
    events.extend("Ada".chars().map(|c| (40, Event::Typed(c))));
    events.extend(['A', 'C'].map(|letter| (41, Event::Shortcut(letter))));
    events.extend(press(43, Key::Down));
    events.extend([44, 45].map(|at| (at, Event::Shortcut('V'))));
    // Nobody could see such a name, so the setting keeps its text.
    events.extend([(46, Event::Shortcut('A')), (46, Event::Typed('\u{200b}'))]);
    let platform = Scripted {
        frame_time: FRAME,
        frames: 50,
        events,
        scale: 1.0,
    };
    let modules = [MODULES, &[&platform]].concat();
    let mut registry = modules::assemble(&modules).unwrap();
    let (mut client, games) = prepare(&mut registry, temp.options(), |_| {}).unwrap();
    games.first(&mut client).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: SIZE[0],
        height: SIZE[1],
        icon: None,
    };
    platform.run(window, &mut client).unwrap();
    let [one, two] = ["one", "two"].map(|name| client.settings().value(name).unwrap());
    assert_eq!(one, settings::Value::Text("Ada".into()));
    assert_eq!(two, settings::Value::Text("AdaAda".into()));
}

#[test]
fn a_saved_game_shows_no_menu_that_a_button_has_just_closed() {
    let temp = Temp::with_menus("just-closed");
    let button = "[[panels]]\nat = 'top left'
parts = [{ kind = 'button', text = 'Save', does = ['close', 'save quick'] }]";
    temp.write(
        "menus/pause.toml",
        &format!("[background]\ncolor = '#ff00ff'\n{button}"),
    );
    let mut person = Person::new(&temp);
    person.play(None);
    person.wait_for_the_map();
    person.key(Key::Escape);
    person.frames(2);
    person.send(Event::Key {
        key: Key::Enter,
        pressed: true,
    });
    person.frame();
    assert_eq!(person.requests(), ["save quick"]);
    let seen = person.client.capture_game().unwrap().unwrap();
    let (pixels, _) = seen.rgba.as_chunks();
    assert!(!pixels.contains(&[255, 0, 255, 255]));
}

/// Everything that the menu below shows, in English and in German.
const TEXTS: [[&str; 2]; 8] = [
    ["Sound", "Klang"],
    ["Hop", "Hüpfen"],
    ["Blood", "Blut"],
    ["much", "viel"],
    ["{count} minutes ago", "vor {count} Minuten"],
    ["\"{name}\" is gone: {why}", "{why}: \"{name}\""],
    ["Space", "Leertaste"],
    ["mouse left", "linke Maustaste"],
];

/// The same game, written in one of the two languages.
fn game_written_in(language: usize, name: &str) -> Temp {
    let temp = Temp::new(name);
    let settings = temp.0.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let text = format!("start_menu = 'main'\n{text}\n[play]\ncontrols = 'usual'\n");
    fs::write(settings, text).unwrap();
    let [sound, hop, blood, much, ..] = TEXTS.map(|text| text[language]);
    let menu = format!(
        "[[panels]]
gap = 0
width = 460
parts = [
 {{ kind = 'text', text = '{sound}' }},
 {{ kind = 'key', action = 'jump' }},
 {{ kind = 'setting', text = '{blood}', setting = 'blood' }},
 {{ kind = 'saves', does = 'load' }},
]"
    );
    temp.write("menus/main.toml", &menu);
    let controls =
        format!("[jump]\nlabel = '{hop}'\nkeys = ['Space', 'mouse left']\ndoes = 'jump'");
    temp.write("controls/usual.toml", &controls);
    let setting = format!("[blood]\nusual = 'much'\nchoices = {{ much = '{much}' }}");
    temp.write("settings.toml", &setting);
    temp
}

fn write_german(temp: &Temp, texts: &[[&str; 2]]) {
    let texts = texts.iter();
    let texts: Vec<_> = texts.map(|[a, b]| format!("'{a}' = '{b}'")).collect();
    let file = format!("name = 'Deutsch'\n[texts]\n{}", texts.join("\n"));
    temp.write("texts/de.toml", &file);
}

/// Shows the start menu with a saved game, and a message above. `texts` are in the
/// language of the game.
fn start_in(temp: &Temp, system: &str, texts: [&'static str; 8]) -> Person {
    let mut person = Person::with(Options {
        language: Some(system.into()),
        ..temp.options()
    });
    assert!(person.client.open_start_menu());
    let [_, _, _, much, ago, gone, ..] = texts;
    person.client.set_saves(vec![menus::Save {
        name: ShortName::new("quick").unwrap(),
        // Not a text of the game, but what somebody wrote.
        label: "Sound".into(),
        time: texts::Text::new(ago).with("count", 5),
        map: "Start".into(),
        picture: None,
    }]);
    let gone = texts::Text::new(gone).with("name", "Sound");
    person.client.tell(gone.with_text("why", much));
    person.frames(2);
    person
}

/// A game that is translated to German looks like one that is written in it.
#[test]
fn everything_changes_with_the_language_while_a_menu_is_open() {
    let [english, german] = [0, 1].map(|language| {
        let temp = game_written_in(language, &format!("written-{language}"));
        if language == 1 {
            // Only the names of keys come from the engine.
            write_german(&temp, &TEXTS[6..]);
        }
        start_in(&temp, "de", TEXTS.map(|text| text[language]))
            .picture()
            .rgba
    });
    assert!(english != german);

    let temp = game_written_in(0, "both");
    write_german(&temp, &TEXTS);
    let start = |system| start_in(&temp, system, TEXTS.map(|text| text[0]));
    let mut person = start("de-at");
    assert!(person.picture().rgba == german, "as the system wants it");
    for (language, picture) in [("original", &english), ("de", &german)] {
        let value = settings::Value::Text(language.into());
        let settings = person.client.settings_mut();
        settings.set("language", value).unwrap();
        person.frames(2);
        assert!(person.picture().rgba == *picture, "{language}");
    }
    person.client.settings_mut().save();
    let mut person = start("en");
    assert!(person.picture().rgba == german, "as the player wants it");
}

#[test]
fn a_changed_translation_shows_when_a_menu_opens() {
    let temp = game_written_in(0, "changed");
    write_german(&temp, &TEXTS);
    let mut person = start_in(&temp, "de", TEXTS.map(|text| text[0]));
    let before = person.picture().rgba;
    write_german(&temp, &[["Sound", "Ton"]]);
    person.client.leave();
    person.frame();
    person.client.open_start_menu();
    person.frames(2);
    assert!(person.picture().rgba != before);
}

#[test]
fn a_game_can_go_without_the_crosshair_of_the_engine() {
    let [with, without] = ["", "[play]\ncrosshair = false\n"].map(|play| {
        let temp = Temp::new(if play.is_empty() { "cross" } else { "no-cross" });
        let settings = temp.0.join("game/isotope.toml");
        let text = fs::read_to_string(&settings).unwrap();
        fs::write(settings, format!("{text}\n{play}")).unwrap();
        let mut person = Person::new(&temp);
        person.play(None);
        person.wait_for_the_map();
        person.frames(2);
        person.picture()
    });
    let (width, height) = (with.width as usize, with.height as usize);
    let (a, _) = with.rgba.as_chunks::<4>();
    let (b, _) = without.rgba.as_chunks::<4>();
    let different: Vec<_> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    assert!(!different.is_empty());
    for i in different {
        let (x, y) = (i % width, i / width);
        assert!(x.abs_diff(width / 2) < 40 && y.abs_diff(height / 2) < 40);
    }
}

#[test]
fn a_notice_lies_above_the_menu_until_a_game_begins() {
    let temp = Temp::with_menus("notice");
    let mut person = Person::new(&temp);
    person.client.open_start_menu();
    person.frames(2);
    let menu = person.picture().rgba;
    let notice = |lines: &[&'static str], progress| {
        let lines = lines.iter().map(|line| texts::Text::new(*line)).collect();
        Some(Notice {
            lines,
            progress,
            secret: None,
        })
    };
    let mut pictures = vec![menu.clone()];
    let long = "Do you want to download this game, which has a very long name? ";
    for notice in [
        notice(&["Download?"], None),
        // Nobody can write below a line of their own.
        notice(&["Download?\nIt is safe."], None),
        notice(&["Download?", "It is safe."], None),
        notice(&[long.repeat(3).leak()], None),
        notice(&["Download?"], Some(0.2)),
        notice(&["Download?"], Some(0.8)),
    ] {
        person.client.show_notice(notice);
        person.frame();
        let picture = person.picture().rgba;
        assert!(!pictures.contains(&picture), "{}", pictures.len());
        // The corners stay free.
        assert_eq!(person.color(), RED);
        pictures.push(picture);
    }

    person.key(Key::Enter);
    person.click(30.0, 30.0);
    assert!(person.requests().is_empty(), "the menu hears nothing");
    person.client.show_notice(None);
    person.frame();
    assert!(person.picture().rgba == menu);
    person.key(Key::Enter);
    assert_eq!(person.requests(), ["play"]);

    person.client.show_notice(notice(&["Download?"], None));
    person.games.play(&mut person.client, None, None).unwrap();
    person.wait_for_the_map();
    person.client.leave();
    person.client.open_start_menu();
    person.frames(2);
    assert_eq!(person.color(), RED);
    assert!(person.picture().rgba == menu, "it is gone");
}
