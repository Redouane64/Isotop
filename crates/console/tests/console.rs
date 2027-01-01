// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Types into the console as a person does, and looks at what it shows and asks for.

use console::{Ask, Console, Game, Known};
use diagnostics::{Message, Messages};
use game_shared::health::{Health, Kind};
use game_shared::protocol::Cheat;
use glam::Vec3;
use net_api::slow::Faults;
use platform_api::{Event, Key, Window};
use render_api::{Renderer, Target};
use requests::Request;
use settings::{Setting, Value};
use std::time::Duration;
use tracing::Level;
use ui::Ui;

struct Clipboard(&'static str);

impl Window for Clipboard {
    fn target(&self) -> Target {
        unreachable!("nobody asks")
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
    fn clipboard(&mut self) -> Option<String> {
        Some(self.0.into())
    }
}

struct Person {
    console: Console,
    messages: Messages,
    ui: Ui,
    renderer: Box<dyn Renderer>,
    allows_cheats: bool,
    health: Option<Health>,
}

const SIZE: [u32; 2] = [480, 270];

impl Person {
    fn new() -> Self {
        let [width, height] = SIZE;
        let messages = Messages::default();
        let mut console = Console::new().unwrap();
        console.show_messages(messages.clone());
        let mut person = Self {
            console,
            messages,
            ui: Ui::new(),
            renderer: (render_soft::BACKEND.create)(Target::Offscreen { width, height }).unwrap(),
            allows_cheats: true,
            health: None,
        };
        person.console.open(&mut person.ui);
        person.frame();
        person
    }

    fn game(&self) -> Game {
        let setting = |name: &str, setting| Known {
            name: name.into(),
            setting,
        };
        let number = Setting::Number {
            value: 1.0,
            min: 0.0,
            max: 1.0,
            step: 0.1,
        };
        let choices = ["easy", "very hard"].map(|name| (name.into(), name.into()));
        let choice = Setting::Choice {
            value: "easy".into(),
            choices: choices.into(),
        };
        Game {
            map: Some("maps/a.map".into()),
            server: Some("Friday evening".into()),
            place: Some(Vec3::new(1.0, -2.0, 0.5)),
            allows_cheats: self.allows_cheats,
            health: self.health.clone(),
            faults: Faults::new(100, 0),
            settings: vec![
                setting("volume", number),
                setting("volume-music", Setting::Switch(true)),
                setting("skill", choice),
            ],
            actions: vec!["jump".into(), "flare".into()],
            maps: vec!["maps/a.map".into(), "maps/b.map".into()],
            views: [
                (debug_shapes::COLLISION, true),
                (debug_shapes::PATHS, false),
            ]
            .map(|(name, is_on)| {
                let description = "What it shows";
                (debug_shapes::View { name, description }, is_on)
            })
            .into(),
            ..Game::default()
        }
    }

    fn frame(&mut self) -> Vec<Ask> {
        let game = self.game();
        let screen = self.ui.begin(SIZE, 1.0);
        let line = self.console.draw(&mut self.ui, screen, &game);
        self.ui.finish(self.renderer.as_mut()).unwrap();
        line.map_or_else(Vec::new, |line| self.console.run(game, &line))
    }

    fn event(&mut self, event: Event) -> Vec<Ask> {
        self.console.event(&mut self.ui, &event);
        self.frame()
    }

    fn press(&mut self, key: Key) -> Vec<Ask> {
        self.event(Event::Key { key, pressed: true })
    }

    fn type_in(&mut self, text: &str) {
        for c in text.chars() {
            self.console.event(&mut self.ui, &Event::Typed(c));
        }
        self.frame();
    }

    fn enter(&mut self, line: &str) -> Vec<Ask> {
        self.type_in(line);
        self.press(Key::Enter)
    }

    /// The text that Tab makes of this.
    fn completed(&mut self, line: &str) -> String {
        self.type_in(line);
        self.press(Key::Tab);
        let line = self.console.line().to_string();
        for _ in line.chars() {
            self.event(Event::Typed('\u{8}'));
        }
        line
    }

    fn shows(&self, text: &str) -> bool {
        self.console.texts().any(|shown| shown.contains(text))
    }

    fn log(&mut self, level: Level, source: &str, text: &str) {
        self.messages.add(Message {
            level,
            source: source.into(),
            text: text.into(),
        });
        self.frame();
    }
}

fn request(text: &str) -> Ask {
    Ask::Request(text.parse().unwrap())
}

#[test]
fn every_command_can_be_found_and_run() {
    let inputs = [
        ("open", "main"),
        ("join", "[::1]:27500#ab"),
        ("save", "quick"),
        ("delete", "quick"),
        ("press", "jump"),
        ("set", "volume 0.5"),
        ("go-to", "1 2 3"),
        ("activate", "gate"),
        ("log", "debug"),
    ];
    let mut person = Person::new();
    person.enter("help");
    let commands = person.console.commands().names();
    let commands: Vec<String> = commands.map(String::from).collect();
    assert!(commands.len() > 20);
    for command in commands {
        assert!(
            person.shows(&format!("\u{2068}{command}")),
            "{command} is in the help"
        );
        assert!(person.completed(&command).starts_with(&command));
        let input = inputs.iter().find(|(name, _)| *name == command);
        let mut fresh = Person::new();
        let asks = fresh.enter(&format!(
            "{command} {}",
            input.map_or("", |(_, input)| input)
        ));
        let lines: Vec<&str> = fresh.console.texts().collect();
        let own = [
            "clear", "help", "log", "network", "settings", "shapes", "status",
        ];
        assert_eq!(
            asks.is_empty(),
            own.contains(&&*command),
            "{command}: {lines:?}"
        );
    }
}

#[test]
fn commands_ask_for_what_was_typed() {
    let mut person = Person::new();
    assert_eq!(
        person.enter("play maps/b.map"),
        [request("play maps/b.map")]
    );
    assert_eq!(person.enter("load"), [request("load")]);
    assert_eq!(person.enter("  quit  "), [request("quit")]);
    let set = |name: &str, value| Ask::Set(name.into(), value);
    let half = [set("volume", Value::Number(0.5))];
    assert_eq!(person.enter("set volume 0.5"), half);
    assert_eq!(person.enter("set value=0.5 name=volume"), half);
    let hard = [set("skill", Value::Text("very hard".into()))];
    assert_eq!(person.enter("set skill \"very hard\""), hard);
    let off = [set("volume-music", Value::Switch(false))];
    assert_eq!(person.enter("set volume-music off"), off);
    let place = Cheat::GoTo(Vec3::new(1.5, -2.0, 0.0));
    assert_eq!(person.enter("go-to 1.5 -2 0"), [Ask::Cheat(place)]);

    for (wrong, why) in [
        ("fly", "there is no command \"fly\""),
        ("set volume", "VALUE is missing; it is: set NAME VALUE"),
        ("set volume loud", "needs a number"),
        ("set volumes 1", "no setting \"volumes\""),
        ("go-to 1 2 high", "z: expected a number"),
        ("go-to 1 2 3 4", "too much"),
        ("play start.map", "is not a file in the maps folder"),
        ("press dance", "no action \"dance\""),
        ("save ../a", "is not a name"),
        ("join a b", "too much"),
        ("join \"a b\"", "an address is one word"),
        ("log loud", "level: expected"),
    ] {
        assert_eq!(person.enter(wrong), [], "{wrong}");
        assert!(
            person.shows(why),
            "{wrong}: {:?}",
            person.console.texts().last()
        );
    }
}

#[test]
fn without_permission_nothing_asks_for_a_cheat() {
    let mut person = Person::new();
    person.allows_cheats = false;
    assert_eq!(person.enter("go-to 1 2 3"), []);
    assert_eq!(person.enter("activate gate"), []);
    assert!(person.shows("doesn't allow cheats"));
}

/// Whoever writes into the log or the clipboard is not the person at the keyboard.
#[test]
fn only_enter_runs_a_line() {
    let mut person = Person::new();
    person.log(
        Level::INFO,
        "game_server",
        "hello\nquit\n> quit\r\n\u{202e}",
    );
    assert_eq!(person.frame(), []);
    assert!(person.shows("hello quit"));
    person.console.say("quit\nquit");
    assert_eq!(person.frame(), []);
    assert_eq!(person.press(Key::Enter), []);

    person.console.event(&mut person.ui, &Event::Shortcut('V'));
    person.ui.exchange(&mut Clipboard("quit\nquit\n"));
    assert_eq!(person.frame(), []);
    assert_eq!(person.console.line(), "quit quit");
}

#[test]
fn up_and_down_go_through_the_history() {
    let mut person = Person::new();
    person.enter("status");
    person.enter("help set");
    person.enter("help set");
    person.type_in("new");
    for (key, line) in [
        (Key::Down, "new"),
        (Key::Up, "help set"),
        (Key::Up, "status"),
        (Key::Up, "status"),
        (Key::Down, "help set"),
        (Key::Down, "new"),
        (Key::Up, "help set"),
    ] {
        person.press(key);
        assert_eq!(person.console.line(), line);
    }
    // The caret is at the end.
    person.type_in("tings");
    assert_eq!(person.console.line(), "help settings");
}

#[test]
fn tab_completes_as_far_as_it_can() {
    let mut person = Person::new();
    for (line, completed) in [
        ("sta", "status "),
        ("se", "set"),
        ("zzz", "zzz"),
        ("erformance", "show-performance "),
        ("set vol", "set volume"),
        ("set volume-", "set volume-music "),
        ("set volume-music of", "set volume-music off "),
        ("set skill v", "set skill \"very hard\" "),
        ("set skill \"very h", "set skill \"very hard\" "),
        ("play ", "play maps/"),
        ("press j", "press jump "),
        ("help activ", "help activate "),
        ("log de", "log debug "),
        ("status ", "status "),
        ("no such ", "no such "),
    ] {
        assert_eq!(person.completed(line), completed, "{line:?}");
    }
}

#[test]
fn messages_can_be_filtered_afterwards() {
    let mut person = Person::new();
    person.log(Level::ERROR, "render_gl", "no picture");
    person.log(Level::INFO, "game_server::movers", "joined");
    person.log(Level::DEBUG, "ui", "a detail");
    let shown =
        |person: &Person| ["no picture", "joined", "a detail"].map(|text| person.shows(text));
    assert_eq!(shown(&person), [true, true, false]);
    person.enter("log debug");
    assert_eq!(shown(&person), [true, true, true]);
    person.enter("log debug SERVER");
    assert_eq!(shown(&person), [false, true, false]);
    person.enter("log error");
    assert_eq!(shown(&person), [true, false, false]);
    person.enter("log off");
    assert_eq!(shown(&person), [false, false, false]);
    person.enter("log info");
    person.enter("clear");
    assert_eq!(person.console.texts().count(), 0);
}

#[test]
fn a_game_can_leave_commands_out() {
    let mut person = Person::new();
    let unknown = person.console.limit(["settings", "fly"]);
    assert_eq!(unknown, ["fly"]);
    let left: Vec<&str> = person.console.commands().names().collect();
    assert_eq!(left, ["clear", "help", "log", "settings"]);
    assert_eq!(person.enter("quit"), []);
    assert!(person.shows("there is no command \"quit\""));
    assert_eq!(person.completed("qui"), "qui");
}

/// A flood of messages stays within its limits, and what someone reads stays in sight.
#[test]
fn many_messages_do_no_harm() {
    let mut person = Person::new();
    for _ in 0..5 {
        for number in 0..1000 {
            person.messages.add(Message {
                level: Level::WARN,
                source: "flood".into(),
                text: format!("{number} {}", "w".repeat(990)),
            });
        }
        person.frame();
        person.press(Key::PageUp);
    }
    assert_eq!(person.console.texts().count(), 2000);
    for _ in 0..300 {
        person.press(Key::PageUp);
    }
    assert_eq!(person.enter("quit"), [Ask::Request(Request::Quit)]);
}

#[test]
fn what_comes_after_enter_in_the_same_frame_waits() {
    let mut person = Person::new();
    person.enter("quit");
    for c in "help".chars() {
        person.console.event(&mut person.ui, &Event::Typed(c));
    }
    for key in [Key::Enter, Key::Up] {
        person
            .console
            .event(&mut person.ui, &Event::Key { key, pressed: true });
    }
    assert_eq!(person.frame(), [], "it runs help, not quit");
    person.frame();
    assert_eq!(person.console.line(), "help");
}

#[test]
fn status_names_the_server() {
    let mut person = Person::new();
    person.enter("status");
    assert!(person.shows("server: Friday evening"));
}

#[test]
fn network_says_how_good_the_connection_is() {
    let mut person = Person::new();
    person.enter("network");
    assert!(person.shows("nothing is known about the connection yet"));
    person.health = Some(Health {
        delay: Some(Duration::from_millis(123)),
        lost_to_player: Some(0.02),
        to_player: 2500.0,
        kinds: vec![
            (Kind::Players, 1500.0),
            (Kind::Entity("door".into()), 400.0),
        ],
        ..Health::default()
    });
    person.enter("network");
    for text in [
        "Delay there and back: 123 ms",
        "Lost on the way to the player: 2 %",
        "Lost on the way to the server: unknown",
        "other players: 1.5 kB/s",
        "door: 0.4 kB/s",
        "simulated: 100 ms there and back, 0 % lost each way",
    ] {
        assert!(person.shows(text), "{text}");
    }
}

#[test]
fn players_can_make_their_own_connection_worse() {
    let mut person = Person::new();
    person.allows_cheats = false;
    for (line, faults) in [
        ("simulate-network 200 5", Faults::new(200, 5)),
        ("simulate-network loss=50", Faults::new(0, 50)),
        ("simulate-network 0 0", Faults::default()),
        ("simulate-network", Faults::default()),
    ] {
        assert_eq!(person.enter(line), [Ask::Simulate(faults)], "{line}");
        assert!(person.shows(&format!("simulated: {faults}")), "{line}");
    }
    for line in ["simulate-network 1001", "simulate-network 0 51"] {
        assert_eq!(person.enter(line), [], "{line}");
    }
}

#[test]
fn views_of_shapes_are_switched_on_and_off() {
    let mut person = Person::new();
    let toggles = |view: &str| Ask::Request(format!("show shapes {view}").parse().unwrap());
    assert_eq!(person.enter("show-shapes paths"), [toggles("paths")]);
    assert!(person.shows("shown: collision, paths"));
    assert_eq!(
        person.enter("show-shapes collision"),
        [toggles("collision")]
    );
    assert!(person.shows("shown: nothing"));
    person.enter("clear");
    // All that are on.
    assert_eq!(person.enter("show-shapes"), [toggles("collision")]);
    assert!(person.shows("shown: nothing"));
    assert_eq!(person.completed("show-shapes pa"), "show-shapes paths ");
    assert_eq!(person.enter("show-shapes walls"), []);
    assert!(person.shows("there is no view \"walls\"; there are collision, paths"));
    assert_eq!(person.enter("shapes"), []);
    assert!(person.shows("collision (on): What it shows"));
    assert!(person.shows("paths: What it shows"));

    person.enter("clear");
    person.allows_cheats = false;
    for line in ["show-shapes paths", "show-shapes"] {
        assert_eq!(person.enter(line), [], "{line}");
    }
    assert!(person.shows("doesn't allow cheats"));
}
