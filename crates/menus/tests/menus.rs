// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Menus that a person uses with the mouse, the keyboard or a controller alone.

use std::borrow::Cow;
use std::time::Duration;

use glam::{Vec2, vec2};
use menus::{
    Action, Context, Did, Menu, Menus, Needed, Picture, Save, Server, Setting, State, Value,
};
use platform_api::{Composing, ControllerButton, Event, Key, MouseButton, Window};
use project::ShortName;
use render_api::{Renderer, Target, TextureData, TextureId, Wrap};
use ui::Ui;
use world::{Channel, ListedPlayer, PlayerName, TalkText, Value as Shown};

struct Game {
    state: State,
    is_trying_settings: bool,
    saves: Vec<Save>,
    players: Vec<ListedPlayer>,
    servers: Vec<Server>,
    waiting: Option<String>,
    sound: bool,
    volume: f64,
    detail: String,
    name: String,
    texture: TextureId,
}

impl Context for Game {
    fn state(&self) -> State {
        self.state
    }

    fn setting(&self, name: &str) -> Option<Setting> {
        Some(match name {
            "sound" => Setting::Switch(self.sound),
            "volume" => Setting::Number {
                value: self.volume,
                min: 0.0,
                max: 1.0,
                step: 0.1,
            },
            "detail" => Setting::Choice {
                value: self.detail.clone(),
                choices: ["low", "high"]
                    .map(|name| (name.into(), name.into()))
                    .into(),
            },
            "name" => Setting::Text {
                value: self.name.clone(),
                max_chars: 5,
            },
            _ => return None,
        })
    }

    fn is_trying_settings(&self) -> bool {
        self.is_trying_settings
    }

    fn action(&self, name: &str) -> Option<Action> {
        (name == "jump").then(|| Action {
            label: "Jump".into(),
            key: "Space".into(),
        })
    }

    fn waiting_action(&self) -> Option<&str> {
        self.waiting.as_deref()
    }

    fn saves(&self) -> &[Save] {
        &self.saves
    }

    fn players(&self) -> &[ListedPlayer] {
        &self.players
    }

    fn servers(&self) -> &[Server] {
        &self.servers
    }

    fn loading(&self) -> f32 {
        0.5
    }

    fn picture(&self, name: &str) -> Option<Picture> {
        (name == "logo").then_some(Picture {
            texture: self.texture,
            size: [2, 1],
        })
    }

    fn translate<'a>(&'a self, text: &'a str) -> Cow<'a, str> {
        // So that a test notices it.
        assert!(!text.contains("Stranger"), "{text}");
        text.into()
    }
}

#[derive(Clone, Copy, Debug)]
enum By {
    Mouse,
    Keyboard,
    Controller,
}

const ALL: [By; 3] = [By::Mouse, By::Keyboard, By::Controller];

struct Player {
    ui: Ui,
    renderer: Box<dyn Renderer>,
    size: [u32; 2],
    menus: Menus,
    game: Game,
    did: Vec<Did>,
}

/// So large that everything is where `RED` finds it at a scale of 100%.
const SIZE: [u32; 2] = [960, 540];

impl Player {
    fn new(files: &[(&str, &str)]) -> Self {
        let target = Target::Offscreen {
            width: SIZE[0],
            height: SIZE[1],
        };
        let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
        let picture = TextureData {
            width: 2,
            height: 1,
            rgba: &[255; 8],
            wrap: Wrap::Clamp,
            has_smaller: false,
        };
        let texture = renderer.create_texture(&picture).unwrap();
        let read = |(name, file): &(&str, &str)| (name.to_string(), menu(file));
        let mut player = Self {
            ui: Ui::new(),
            renderer,
            size: SIZE,
            menus: Menus::new(files.iter().map(read).collect()),
            game: Game {
                state: State::default(),
                is_trying_settings: false,
                saves: Vec::new(),
                players: Vec::new(),
                servers: Vec::new(),
                waiting: None,
                sound: false,
                volume: 0.5,
                detail: "low".into(),
                name: "Al".into(),
                texture,
            },
            did: Vec::new(),
        };
        assert!(player.menus.handle(&"open a".parse().unwrap()));
        player.frame();
        player
    }

    fn frame(&mut self) {
        let screen = self.ui.begin(self.size, 1.0);
        for did in self.menus.draw(&mut self.ui, screen, &self.game) {
            if let Did::Changed { setting, value } = &did {
                match (&**setting, value) {
                    ("sound", Value::Switch(is_on)) => self.game.sound = *is_on,
                    ("volume", Value::Number(volume)) => self.game.volume = *volume,
                    ("detail", Value::Text(detail)) => self.game.detail = detail.clone(),
                    ("name", Value::Text(name)) => self.game.name = name.clone(),
                    _ => panic!("{did:?}"),
                }
            }
            self.did.push(did);
        }
        self.ui.finish(self.renderer.as_mut()).unwrap();
    }

    fn send(&mut self, events: &[Event]) {
        for event in events {
            self.ui.event(event);
        }
        self.frame();
    }

    fn key(&mut self, key: Key) {
        self.send(&[true, false].map(|pressed| Event::Key { key, pressed }));
    }

    fn controller(&mut self, button: ControllerButton) {
        self.send(&[true, false].map(|pressed| Event::Controller { button, pressed }));
    }

    fn point(&mut self, at: Vec2) {
        self.send(&[Event::PointerMoved { x: at.x, y: at.y }]);
    }

    fn mouse(&mut self, pressed: bool) {
        let button = MouseButton::Left;
        self.send(&[Event::MouseButton { button, pressed }]);
    }

    /// Up (-1), down (1) and so on.
    fn go(&mut self, by: By, x: i32, y: i32) {
        use ControllerButton as Pad;
        let (key, button) = match (x, y) {
            (0, 1) => (Key::Down, Pad::Down),
            (0, _) => (Key::Up, Pad::Up),
            (1, _) => (Key::Right, Pad::Right),
            _ => (Key::Left, Pad::Left),
        };
        match by {
            By::Keyboard => self.key(key),
            By::Controller => self.controller(button),
            By::Mouse => panic!("it points instead"),
        }
    }

    fn choose(&mut self, by: By) {
        match by {
            By::Mouse => {
                self.mouse(true);
                self.mouse(false);
            }
            By::Keyboard => self.key(Key::Enter),
            By::Controller => self.controller(ControllerButton::South),
        }
        // Another menu or a question is there from the next frame on.
        self.frame();
    }

    /// Moves to the part with this number among those that can be chosen, by looking
    /// for it as a person would.
    fn find(&mut self, by: By, id: &str) {
        let is_there = |player: &Self| player.ui.focus() == Some(id);
        match by {
            By::Mouse => {
                for y in (0..self.size[1]).step_by(8) {
                    self.point(vec2(self.size[0] as f32 / 2.0, y as f32));
                    if is_there(self) {
                        return;
                    }
                }
            }
            _ => {
                for y in [-1, 1] {
                    for _ in 0..40 {
                        if is_there(self) {
                            return;
                        }
                        self.go(by, 0, y);
                    }
                }
            }
        }
        panic!("{id} is out of reach: {by:?}");
    }

    /// Without what the menus did themselves.
    fn did(&mut self) -> Vec<Did> {
        let mut did = std::mem::take(&mut self.did);
        did.retain(|did| !matches!(did, Did::Went(_)));
        did
    }

    /// What the program was asked to do, as text.
    fn asked(&mut self) -> Vec<String> {
        let asked = self.did().into_iter().filter_map(|did| match did {
            Did::Asked(request) => Some(request.to_string()),
            _ => None,
        });
        asked.collect()
    }
}

fn menu(file: &str) -> Menu {
    Menu::read(file.as_bytes()).unwrap_or_else(|error| panic!("{error}\n{file}"))
}

fn name(text: &str) -> ShortName {
    ShortName::new(text).unwrap()
}

fn save(text: &str) -> Save {
    Save {
        name: name(text),
        label: text.into(),
        time: "today".into(),
        map: "start".into(),
        picture: None,
    }
}

fn button(text: &str, does: &str) -> String {
    format!("[[panels.parts]]\nkind = 'button'\ntext = '{text}'\ndoes = {does}\n")
}

const PARTS: &str = "[[panels]]
    parts = [
        { kind = 'button', text = 'Play', does = ['play', 'close'] },
        { kind = 'setting', text = 'Sound', setting = 'sound' },
        { kind = 'setting', text = 'Volume', setting = 'volume' },
        { kind = 'setting', text = 'Detail', setting = 'detail' },
        { kind = 'key', action = 'jump', waiting = 'Press a key' },
        { kind = 'saves', does = 'load' },
        { kind = 'button', text = 'Quit', does = 'quit', asks = 'Really?', yes = 'Yes', no = 'No' },
        { kind = 'setting', text = 'Name', setting = 'name' },
    ]";

#[test]
fn every_part_works_with_each_input_alone() {
    for by in ALL {
        let mut player = Player::new(&[("a", PARTS)]);
        player.game.saves = vec![save("one"), save("two")];
        player.frame();
        let changed = |setting, value| Did::Changed {
            setting: name(setting),
            value,
        };

        player.find(by, "menu a 0 1");
        assert_eq!(player.did(), []);
        player.choose(by);
        assert_eq!(player.did(), [changed("sound", Value::Switch(true))]);
        player.choose(by);
        assert_eq!(player.did(), [changed("sound", Value::Switch(false))]);

        player.find(by, "menu a 0 2");
        match by {
            By::Mouse => {
                // The panel ends 600 from the left, and its slider before the number.
                let y = player.pointer_y();
                player.point(vec2(490.0, y));
                player.mouse(true);
                player.point(vec2(900.0, y));
                assert_eq!(player.game.volume, 1.0);
                player.point(vec2(0.0, y));
                player.mouse(false);
                assert_eq!(player.game.volume, 0.0);
                player.did();
                // On its name, a click changes nothing.
                player.point(vec2(390.0, y));
                player.choose(by);
                assert_eq!(player.did(), []);
            }
            _ => {
                player.go(by, 1, 0);
                assert_eq!(player.did(), [changed("volume", Value::Number(0.6))]);
                for _ in 0..9 {
                    player.go(by, -1, 0);
                }
                assert_eq!(player.game.volume, 0.0);
                assert_eq!(player.ui.focus(), Some("menu a 0 2"));
                player.did();
            }
        }

        player.find(by, "menu a 0 3");
        for detail in ["high", "low"] {
            player.choose(by);
            let expected = changed("detail", Value::Text(detail.into()));
            assert_eq!(player.did(), [expected]);
        }

        player.find(by, "menu a 0 4");
        player.choose(by);
        assert_eq!(player.did(), [Did::ChangeKey(name("jump"))]);

        player.find(by, "menu a 0 5 two");
        player.choose(by);
        assert_eq!(player.asked(), ["load two"]);

        player.find(by, "menu a 0 6");
        player.choose(by);
        assert_eq!(player.ui.focus(), Some("menu a asks 2"), "no");
        player.find(by, "menu a asks 1");
        player.choose(by);
        assert_eq!(player.asked(), ["quit"]);

        player.find(by, "menu a 0 7");
        player.send(&[Event::Typed('i')]);
        assert_eq!(player.did(), [changed("name", Value::Text("Ali".into()))]);

        player.find(by, "menu a 0 0");
        player.choose(by);
        assert_eq!(player.asked(), ["play", "close"]);
    }
}

impl Player {
    /// The middle of the part that the pointer found from above.
    fn pointer_y(&mut self) -> f32 {
        for y in (0..self.size[1]).step_by(2) {
            let id = self.ui.focus().unwrap().to_string();
            self.point(vec2(480.0, y as f32));
            if id != "menu a 0 2" && self.ui.focus() == Some("menu a 0 2") {
                return y as f32 + 10.0;
            }
        }
        panic!("the slider is out of reach");
    }
}

#[test]
fn choices_go_both_ways_with_keys_but_not_around() {
    for by in [By::Keyboard, By::Controller] {
        let mut player = Player::new(&[("a", PARTS)]);
        player.find(by, "menu a 0 3");
        player.go(by, -1, 0);
        assert_eq!(player.game.detail, "low");
        player.go(by, 1, 0);
        player.go(by, 1, 0);
        assert_eq!(player.game.detail, "high");
        player.go(by, -1, 0);
        assert_eq!(player.game.detail, "low");
    }
}

#[test]
fn a_question_is_answered_with_no_unless_someone_moves() {
    for by in [By::Keyboard, By::Controller] {
        let mut player = Player::new(&[("a", PARTS)]);
        player.find(by, "menu a 0 6");
        player.choose(by);
        player.choose(by);
        assert_eq!(player.asked(), [""; 0]);
        assert_eq!(player.ui.focus(), Some("menu a 0 6"), "back where it was");
        // Escape answers no, and leaves the menu open.
        player.choose(by);
        match by {
            By::Keyboard => player.key(Key::Escape),
            _ => player.controller(ControllerButton::East),
        }
        assert_eq!(player.asked(), [""; 0]);
        assert!(player.menus.is_open());
        player.frame();
        player.choose(by);
        assert_eq!(player.ui.focus(), Some("menu a asks 2"), "it asks again");
    }
}

#[test]
fn nothing_behind_a_question_can_be_clicked() {
    let mut player = Player::new(&[("a", PARTS)]);
    player.find(By::Mouse, "menu a 0 6");
    player.choose(By::Mouse);
    for y in (0..540).step_by(8) {
        player.point(vec2(370.0, y as f32));
        assert!(player.ui.focus().unwrap().starts_with("menu a asks"));
    }
}

#[test]
fn menus_lie_on_one_another() {
    let a = format!(
        "music = 'calm'\nescape_closes = false\n[[panels]]\n{}{}",
        button("Other", "'press jump'"),
        button("B", "'open b'"),
    );
    let b = format!(
        "pauses = true\n[[panels]]\n{}{}{}{}",
        button("C", "'open c'"),
        button("A", "'open a'"),
        button("Back", "'back'"),
        button("Missing", "'open d'"),
    );
    let c = format!("music = 'loud'\n[[panels]]\n{}", button("Close", "'close'"));
    let mut player = Player::new(&[("a", &a), ("b", &b), ("c", &c)]);
    let enter = |player: &mut Player, menu: &str| {
        player.choose(By::Keyboard);
        let focus = player.ui.focus().unwrap();
        assert!(focus.starts_with(&format!("menu {menu} ")), "{focus}");
    };
    player.key(Key::Escape);
    assert!(player.menus.is_open(), "the game doesn't allow it");
    player.key(Key::Down);
    enter(&mut player, "b");
    assert!(player.menus.pauses());
    assert_eq!(player.menus.music(), Some("calm"));
    enter(&mut player, "c");
    assert!(player.menus.pauses(), "the one below still wants it");
    assert_eq!(player.menus.music(), Some("loud"));

    player.key(Key::Escape);
    player.frame();
    assert_eq!(player.ui.focus(), Some("menu b 0 0"));
    player.key(Key::Up);
    player.key(Key::Down);
    player.key(Key::Down);
    enter(&mut player, "a");
    assert!(!player.menus.pauses());
    assert_eq!(player.ui.focus(), Some("menu a 0 1"), "where it was left");

    enter(&mut player, "b");
    player.find(By::Keyboard, "menu b 0 3");
    enter(&mut player, "b");
    // Back to a, although a has been open twice.
    player.find(By::Keyboard, "menu b 0 1");
    enter(&mut player, "a");
    enter(&mut player, "b");
    enter(&mut player, "c");
    player.choose(By::Keyboard);
    assert!(!player.menus.is_open());
    assert_eq!(player.asked(), [""; 0], "all of this happens in the menus");
    assert!(!player.menus.handle(&"quit".parse().unwrap()));
}

#[test]
fn what_follows_a_request_waits_for_the_program() {
    let does = "['open b', 'leave', 'open a', 'back']";
    let leave = format!("[[panels]]\n{}", button("Leave", does));
    let mut player = Player::new(&[("a", &leave), ("b", "[[panels]]")]);
    player.choose(By::Keyboard);
    let went = player.did.iter().filter(|did| matches!(did, Did::Went(_)));
    let open = Did::Went("open b".parse().unwrap());
    assert_eq!(went.collect::<Vec<_>>(), [&open]);
    assert_eq!(player.asked(), ["leave", "open a", "back"]);
    assert!(player.menus.is_open());
    // Without a game, the first menu can't be closed.
    assert!(player.menus.show_only(Some("a"), true));
    for request in ["back", "close", "open b", "close"] {
        assert!(player.menus.handle(&request.parse().unwrap()));
        assert!(player.menus.is_open());
    }
    player.frame();
    assert_eq!(player.ui.focus(), Some("menu a 0 0"));
    assert!(!player.menus.show_only(Some("missing"), true));
    assert!(!player.menus.is_open());
}

#[test]
fn parts_show_only_when_something_is_so() {
    let conditions = [
        "playing",
        "not playing",
        "has save",
        "alone",
        "no save",
        "has save one",
        "no save one",
        "trying settings",
    ];
    let parts = conditions.map(|when| {
        let shown = button(when, "'quit'");
        format!("{shown}when = '{when}'\n{shown}enabled_when = '{when}'\n")
    });
    let file = format!("[[panels]]\ncolumns = 2\n{}", parts.concat());
    let mut player = Player::new(&[("a", &file)]);
    // All that Tab reaches.
    let mut reach = |state, is_trying_settings, saves| {
        player.game.state = state;
        player.game.is_trying_settings = is_trying_settings;
        player.game.saves = saves;
        player.frame();
        let mut found = Vec::new();
        for _ in 0..16 {
            player.key(Key::Tab);
            let id = player
                .ui
                .focus()
                .unwrap()
                .strip_prefix("menu a 0 ")
                .unwrap();
            found.push(id.parse::<usize>().unwrap());
        }
        found.sort_unstable();
        found.dedup();
        found
    };
    let playing = |is_alone| State {
        is_playing: true,
        is_alone,
    };
    let nothing = State::default();
    assert_eq!(reach(nothing, false, vec![]), [2, 3, 8, 9, 12, 13]);
    let found = reach(playing(false), false, vec![]);
    assert_eq!(found, [0, 1, 8, 9, 12, 13]);
    let found = reach(playing(true), false, vec![save("one")]);
    assert_eq!(found, [0, 1, 4, 5, 6, 7, 10, 11]);
    let found = reach(nothing, true, vec![save("two")]);
    assert_eq!(found, [2, 3, 4, 5, 12, 13, 14, 15]);
}

#[test]
fn columns_are_as_wide_as_the_panel_says() {
    let file = |more: &str| {
        let panel = "[[panels]]\nat = 'top left'\nmargin = [0, 0]\nwidth = 400\npadding = 0\n";
        let buttons = button("a", "'quit'") + &button("b", "'quit'") + &button("c", "'quit'");
        format!("{panel}gap = 0\ncolumns = 2\n{more}\n{buttons}")
    };
    // The first column ends at 200 if both are equal, at 300 with three shares of four,
    // and at 100 with one.
    for (more, ends) in [
        ("", 200.0),
        ("column_widths = [3, 1]", 300.0),
        ("column_widths = [25, 75]", 100.0),
    ] {
        let mut player = Player::new(&[("a", &file(more))]);
        for (x, y, part) in [
            (ends - 10.0, 5.0, 0),
            (ends + 10.0, 5.0, 1),
            (398.0, 5.0, 1),
            // The next row has the same columns.
            (ends - 10.0, 45.0, 2),
        ] {
            player.point(vec2(x, y));
            let id = format!("menu a 0 {part}");
            assert_eq!(player.ui.focus(), Some(&*id), "{more}: {x}");
        }
    }
    for bad in [
        "column_widths = [1]",
        "column_widths = [1, 1, 1]",
        "column_widths = [0, 1]",
        "column_widths = [1, 101]",
        "column_widths = 'wide'",
    ] {
        assert!(Menu::read(file(bad).as_bytes()).is_err(), "{bad}");
    }
    let error = Menu::read(b"[[panels]]\ncolumn_widths = [1, 2]").unwrap_err();
    assert!(error.fix.unwrap().contains("as many"));
}

#[test]
fn a_menu_takes_over_the_look_that_it_does_not_have() {
    let own = "[style]\nsize = 30\n[background]\ncolor = '#102030'\n[sounds]\nmove = 'tick'\n";
    let whole = |more: &str| format!("{more}[[panels]]\n{0}{0}", button("Play", "'play'"));
    let other = whole("[style]\nsize = 9\n");
    let picture = |files: &[(&str, &str)]| {
        let mut player = Player::new(files);
        let screen = player.ui.begin(SIZE, 1.0);
        player.menus.draw(&mut player.ui, screen, &player.game);
        let overlay = player.ui.finish(player.renderer.as_mut()).unwrap();
        format!("{:?}", overlay.vertices)
    };
    let wanted = picture(&[("a", &whole(own))]);
    let like = |name| whole(&format!("like = '{name}'\n"));
    assert_eq!(picture(&[("a", &like("b")), ("b", &whole(own))]), wanted);
    let step = [("a", &*like("b")), ("b", &like("c")), ("c", &whole(own))];
    assert_eq!(picture(&step), wanted);
    assert_ne!(
        picture(&[("a", &whole("like = 'b'\n[style]\n")), ("b", &whole(own))]),
        wanted
    );
    // Neither one that is missing nor a circle does any harm.
    let plain = picture(&[("a", &whole(""))]);
    assert_eq!(picture(&[("a", &like("b"))]), plain);
    assert_eq!(picture(&[("a", &like("b")), ("b", &like("a"))]), plain);
    assert_ne!(picture(&[("a", &like("b")), ("b", &other)]), plain);

    let mut player = Player::new(&[("a", &like("b")), ("b", &whole(own))]);
    player.frame();
    player.key(Key::Down);
    player.frame();
    assert_eq!(player.did(), [Did::Heard(name("tick"))]);
}

#[test]
fn a_long_menu_scrolls_to_what_has_the_focus() {
    let buttons: String = (0..30).map(|i| button(&i.to_string(), "'quit'")).collect();
    let file = format!("[[panels]]\n{buttons}");
    // The second is smaller than a screen may be, so all of it shrinks.
    for size in [SIZE, [240, 135], [200, 540]] {
        let mut player = Player::new(&[("a", &file)]);
        player.size = size;
        player.frame();
        for by in [By::Keyboard, By::Controller] {
            player.find(by, "menu a 0 29");
            player.frame();
            assert!(player.sees("menu a 0 29"), "{size:?}");
            assert!(!player.sees("menu a 0 0"), "{size:?}");
            player.find(by, "menu a 0 0");
            player.frame();
            assert!(player.sees("menu a 0 0"), "{size:?}");
        }
        // With the wheel.
        let middle = Vec2::from(size.map(|side| side as f32 / 2.0));
        player.point(middle);
        player.send(&[Event::Scrolled {
            dx: 0.0,
            dy: -9000.0,
        }]);
        player.find(By::Mouse, "menu a 0 29");
        player.choose(By::Mouse);
        assert_eq!(player.asked(), ["quit"]);
    }
}

#[test]
fn a_long_text_can_be_read_with_keys() {
    let text = "[[panels.parts]]\nkind = 'text'\ntext = 'word'\nstyle = { size = 100 }\n";
    let file = format!(
        "[[panels]]\n{}{}{}",
        button("Back", "'back'"),
        text.repeat(20),
        button("End", "'quit'"),
    );
    // Without the last button, nothing below the first can have the focus.
    let only_text = file.replace("does = 'quit'", "does = 'quit'\nwhen = 'playing'");
    for by in [By::Keyboard, By::Controller] {
        let mut player = Player::new(&[("a", &only_text)]);
        assert!(player.sees("menu a 0 0"));
        player.go(by, 0, 1);
        player.go(by, 0, 1);
        player.frame();
        assert!(!player.sees("menu a 0 0"));
        for _ in 0..3 {
            player.go(by, 0, -1);
        }
        assert!(player.sees("menu a 0 0"));
    }
}

impl Player {
    /// Whether a person can click it somewhere in the middle of the screen. Changes
    /// the focus, but not what is scrolled.
    fn sees(&mut self, id: &str) -> bool {
        let x = self.size[0] as f32 / 2.0;
        (0..self.size[1]).step_by(3).any(|y| {
            // Only one that is in sight can be held.
            self.point(vec2(x, y as f32));
            self.mouse(true);
            let is_held = self.ui.drag().is_some() && self.ui.focus() == Some(id);
            self.point(Vec2::ZERO);
            self.mouse(false);
            is_held
        })
    }
}

#[test]
fn moving_and_choosing_can_be_heard() {
    let file = format!(
        "sounds = {{ move = 'tick', choose = 'click' }}\n[[panels]]\n{}{}",
        button("One", "'quit'"),
        button("Two", "'open a'"),
    );
    let mut player = Player::new(&[("a", &file)]);
    player.frame();
    assert_eq!(player.did(), [], "opening it is silent");
    player.key(Key::Down);
    assert_eq!(player.did(), [Did::Heard(name("tick"))]);
    player.key(Key::Down);
    assert_eq!(player.did(), []);
    player.choose(By::Keyboard);
    assert_eq!(player.did(), [Did::Heard(name("click"))]);
}

#[test]
fn a_part_without_its_setting_or_action_cannot_be_chosen() {
    let file = "[[panels]]
        parts = [
            { kind = 'setting', text = 'Other', setting = 'other' },
            { kind = 'key', action = 'other' },
            { kind = 'progress' },
            { kind = 'picture', picture = 'logo' },
            { kind = 'picture', picture = 'missing' },
            { kind = 'space', height = 20 },
            { kind = 'saves', does = 'load', empty = 'None' },
        ]";
    let mut player = Player::new(&[("a", file)]);
    player.game.waiting = Some("other".into());
    player.frame();
    assert_eq!(player.ui.focus(), None);
    player.key(Key::Enter);
    assert_eq!(player.did(), []);
}

#[test]
fn a_list_of_saved_games_asks_about_the_chosen_one() {
    let file = "[[panels]]
        [[panels.parts]]
        kind = 'saves'
        does = ['delete', 'reset settings']
        asks = 'Delete it?'
        yes = 'Yes'
        no = 'No'";
    let mut player = Player::new(&[("a", file)]);
    player.game.saves = vec![save("one"), save("two")];
    player.frame();
    player.find(By::Keyboard, "menu a 0 0 two");
    player.choose(By::Keyboard);
    player.key(Key::Up);
    player.choose(By::Keyboard);
    assert_eq!(player.asked(), ["delete two", "reset settings"]);
}

#[test]
fn mistakes_have_a_line_and_say_what_belongs_there() {
    let start = "[[panels]]\n[[panels.parts]]\nkind = 'button'\ntext = 'a'\n";
    let say = "[[panels]]\n[[panels.parts]]\nkind = 'say'\n";
    let list = "[[panels]]\n[[panels.parts]]\nkind = 'players'\n";
    let named = format!("{list}columns = ['name']\n");
    let servers = "[[panels]]\n[[panels.parts]]\nkind = 'servers'\n";
    let joins = format!("{servers}columns = ['name']\ndoes = 'join'\n");
    let address = "[[panels]]\n[[panels.parts]]\nkind = 'address'\n";
    for (file, line, expected) in [
        ("pause = true".to_string(), Some(1), "pauses"),
        ("pauses = 1".into(), Some(1), "boolean"),
        ("[background]\ncolor = 'red'".into(), Some(2), "#rrggbb"),
        ("[background]\npicture = '../a'".into(), Some(2), "textures"),
        ("[style]\nsize = 500".into(), Some(2), "from 6 to 200"),
        ("[style]\nfocused = { size = 9 }".into(), Some(2), "fill"),
        ("[[panels]]\nat = 'middle'".into(), Some(2), "bottom left"),
        ("[[panels]]\nmargin = [1, 9e9]".into(), Some(2), "2000"),
        (format!("{start}does = 'close me'"), Some(5), "`open MENU`"),
        (
            format!("{start}does = ['close', 'x']"),
            Some(5),
            "`open MENU`",
        ),
        (format!("{start}does = 'save'"), Some(2), "`save NAME`"),
        (start.into(), Some(2), "does = "),
        (format!("{start}action = 'jump'"), Some(2), "`does`"),
        (
            format!("{start}does = 'quit'\nasks = '?'"),
            Some(2),
            "`yes`",
        ),
        (format!("{start}when = 'late'"), Some(5), "not playing"),
        (
            format!("{start}when = 'no save /'"),
            Some(5),
            "no save NAME",
        ),
        (
            format!("{start}when = 'has saved'"),
            Some(5),
            "has save NAME",
        ),
        (
            "[[panels]]\n[[panels.parts]]\n".into(),
            Some(2),
            "`progress`",
        ),
        (format!("{start}does = 'mute'"), Some(2), "a request"),
        (format!("{say}waiting = 'a'"), Some(2), "`channel`"),
        (format!("{say}channel = 'My Team'"), Some(4), "32 small"),
        (format!("{say}does = 'save'"), Some(2), "`save NAME`"),
        (format!("{say}does = 'shout'"), Some(4), "`open MENU`"),
        (list.into(), Some(2), "columns = "),
        (format!("{list}columns = []"), Some(2), "1 to 8"),
        (format!("{list}columns = ['A b']"), Some(4), "`delay`"),
        (
            format!("{list}columns = ['name', 'name']"),
            Some(2),
            "different",
        ),
        (format!("{named}titles = ['a', 'b']"), Some(2), "as many as"),
        (format!("{named}does = 'close'"), Some(2), "only \"mute\""),
        (format!("{named}enabled_when = 'playing'"), Some(2), "mute"),
        (format!("{named}text = 'a'"), Some(2), "`titles`"),
        (
            format!("{list}columns = [{}]", "'a', ".repeat(9)),
            Some(4),
            "at most 8",
        ),
        (format!("{start}does = 'join'"), Some(2), "`join ADDRESS`"),
        (format!("{start}does = 'favorite'"), Some(2), "a request"),
        (servers.into(), Some(2), "\"join\" or"),
        (format!("{servers}does = 'join'"), Some(2), "`favorite`"),
        (format!("{joins}titles = ['a', 'b']"), Some(2), "as many as"),
        (format!("{joins}shows = []"), Some(2), "`nearby`"),
        (
            format!("{joins}shows = ['recent', 'recent']"),
            Some(2),
            "`nearby`",
        ),
        (format!("{joins}shows = ['far']"), Some(6), "`nearby`"),
        (format!("{joins}other_games = 1"), Some(6), "boolean"),
        (format!("{joins}sort = 'name'"), Some(2), "`shows`"),
        (
            format!("{servers}does = 'join'\ncolumns = ['points']"),
            Some(2),
            "`players`",
        ),
        (
            format!("{servers}columns = ['name']\ndoes = 'close'"),
            Some(2),
            "\"favorite\"",
        ),
        (format!("{address}does = 'close'"), Some(2), "`text`"),
        ("[[panels]]\n".repeat(17), None, "at most 16"),
        ("pauses = true".into(), Some(1), "[[panels]]"),
        ("panels = []".into(), None, "[[panels]]"),
    ] {
        let error = Menu::read(file.as_bytes()).unwrap_err();
        let fix = error.fix.clone().unwrap_or_default();
        assert!(fix.contains(expected), "{file}\n{error}\n{fix}");
        if line.is_some() {
            assert_eq!(error.line, line, "{file}\n{error}");
        }
    }
}

#[test]
fn what_is_missing_is_found_with_its_line() {
    let file = "like = 'd'
music = 'song'\nsounds.move = 'tick'\nbackground.picture = 'sky'\n[[panels]]
        parts = [
            { kind = 'button', text = 'a', does = ['open b', 'play maps/x.map'] },
            { kind = 'button', text = 'a', does = ['open a', 'press run'] },
            { kind = 'picture', picture = 'logo' },
            { kind = 'setting', text = 'a', setting = 'volume' },
            { kind = 'key', action = 'jump' },
            { kind = 'saves', does = ['load', 'open c'] },
        ]";
    let menus = [("a".to_string(), menu(file))].into();
    let found = |has: fn(Needed) -> bool| {
        let mistakes = menus::check(&menus, has).into_iter();
        let mut lines: Vec<_> = mistakes.map(|mistake| mistake.to_string()).collect();
        lines.sort();
        lines
    };
    assert_eq!(
        found(|needed| !matches!(needed, Needed::Menu(_))),
        [
            "menus/a.toml, line 12: there is no menus/c.toml",
            "menus/a.toml, line 7: there is no menus/b.toml",
            "menus/a.toml: there is no menus/d.toml",
        ]
    );
    assert_eq!(
        found(|needed| { !matches!(needed, Needed::Action(_) | Needed::Map(_) | Needed::Menu(_)) }),
        [
            "menus/a.toml, line 11: the game has no action `jump`",
            "menus/a.toml, line 12: there is no menus/c.toml",
            "menus/a.toml, line 7: there is no maps/x.map",
            "menus/a.toml, line 7: there is no menus/b.toml",
            "menus/a.toml, line 8: the game has no action `run`",
            "menus/a.toml: there is no menus/d.toml",
        ]
    );
    assert_eq!(found(|_| false).len(), 11);
}

#[test]
fn the_examples_in_the_documentation_are_valid() {
    let text = include_str!("../../../docs/menus.md").replace("\r\n", "\n");
    let mut examples = vec![String::new()];
    for line in text.lines() {
        match line.strip_prefix("    ") {
            Some(code) => *examples.last_mut().unwrap() += &format!("{code}\n"),
            // Empty lines are part of an example.
            None if line.is_empty() => {}
            None => examples.push(String::new()),
        }
    }
    examples.retain(|example| !example.is_empty());
    let [pause, saves, new, chat, messages, colors, list, find, plain] = &examples[..] else {
        panic!("there are other examples: {examples:#?}");
    };
    let mut player = Player::new(&[("a", pause), ("load", "[[panels]]")]);
    player.game.saves = vec![save("one")];
    player.frame();
    player.find(By::Keyboard, "menu a 0 1");
    player.choose(By::Keyboard);
    assert!(!player.menus.is_open());
    menu(&format!("[[panels]]\n{saves}{new}"));
    menu(&format!("{plain}[[panels]]"));
    menu(messages);
    menu(&format!("[[panels]]\n{colors}"));

    let mut player = Player::new(&[("a", chat)]);
    player.write("hi");
    player.key(Key::Enter);
    assert_eq!(player.did(), [said("team", "hi")]);
    assert!(!player.menus.is_open());
    let mut player = Player::new(&[("a", list)]);
    player.game.players = vec![listed(1, "Ann"), listed(2, "Bob")];
    player.frame();
    player.choose(By::Keyboard);
    assert_eq!(player.did(), [muted(1, true)]);
    let mut player = Player::new(&[("a", find)]);
    player.game.servers = vec![server(1, "Ann's")];
    player.frame();
    player.find(By::Keyboard, &row(1));
    player.choose(By::Keyboard);
    assert_eq!(player.asked(), ["join 192.0.2.1:27500"]);
}

#[test]
fn a_menu_shows_the_saved_games_only_a_few_times() {
    let menu = |count: usize| {
        let list = "{ kind = 'saves', does = 'load' },".repeat(count);
        menus::Menu::read(format!("[[panels]]\nparts = [{list}]").as_bytes())
    };
    assert!(menu(4).is_ok());
    let error = menu(5).unwrap_err().to_string();
    assert!(error.contains("at most 4"), "{error}");
}

fn said(channel: &str, text: &str) -> Did {
    Did::Said {
        channel: Channel::new(channel).unwrap(),
        text: TalkText::new(text).unwrap(),
    }
}

fn muted(player: u32, is_muted: bool) -> Did {
    Did::Muted { player, is_muted }
}

fn listed(number: u32, name: &str) -> ListedPlayer {
    ListedPlayer {
        number,
        name: PlayerName::new(name).unwrap(),
        is_you: false,
        is_muted: false,
        delay: None,
        columns: Default::default(),
    }
}

impl Player {
    fn write(&mut self, text: &str) {
        let typed: Vec<_> = text.chars().map(Event::Typed).collect();
        self.send(&typed);
    }

    /// Everything that is on the screen now.
    fn drawn(&mut self) -> String {
        let screen = self.ui.begin(self.size, 1.0);
        self.menus.draw(&mut self.ui, screen, &self.game);
        let overlay = self.ui.finish(self.renderer.as_mut()).unwrap();
        format!("{:?}", overlay.vertices)
    }
}

/// The field is neither the first part nor in the first panel.
const CHAT: &str = "[[panels]]
    at = 'top'
    parts = [{ kind = 'button', text = 'Other', does = 'open b' }]
    [[panels]]
    parts = [
        { kind = 'button', text = 'Close', does = 'close' },
        { kind = 'say', text = 'Not now', when = 'alone' },
        { kind = 'say', channel = 'team', text = 'Write' },
    ]";

#[test]
fn people_write_to_others_at_once() {
    let mut player = Player::new(&[("a", CHAT), ("b", "[[panels]]")]);
    assert_eq!(player.ui.focus(), Some("menu a 1 2"));
    player.write("  hi \u{202e}you ");
    player.key(Key::Enter);
    assert_eq!(player.did(), [said("team", "hi you")]);
    // The field is empty again, and still open.
    for nothing in ["", "  "] {
        player.write(nothing);
        player.key(Key::Enter);
        assert_eq!(player.did(), []);
    }
    player.write("more");
    player.key(Key::Enter);
    assert_eq!(player.did(), [said("team", "more")]);

    // What someone typed waits behind another menu, but not after closing this one.
    player.write("half");
    for request in ["open b", "back"] {
        player.menus.handle(&request.parse().unwrap());
        player.frame();
    }
    player.write(" of it");
    player.key(Key::Enter);
    assert_eq!(player.did(), [said("team", "half of it")]);
    player.write("gone");
    player.key(Key::Escape);
    assert!(!player.menus.is_open());
    player.menus.handle(&"open a".parse().unwrap());
    player.frame();
    player.write("new");
    player.key(Key::Enter);
    assert_eq!(player.did(), [said("team", "new")]);
}

#[test]
fn a_field_to_write_in_closes_also_when_it_is_empty() {
    let file = "[[panels]]\nparts = [{ kind = 'say', does = ['quit', 'close'] }]";
    let mut player = Player::new(&[("a", file)]);
    player.key(Key::Enter);
    assert_eq!(player.asked(), ["quit", "close"]);
    player.write("bye");
    player.key(Key::Enter);
    let asked = ["quit", "close"].map(|request| Did::Asked(request.parse().unwrap()));
    let [quit, close] = asked;
    assert_eq!(player.did(), [said("", "bye"), quit, close]);
}

#[test]
fn nobody_can_write_more_than_is_sent() {
    for (letter, count) in [('a', 200), ('é', 100), ('𝄞', 50)] {
        let mut player = Player::new(&[("a", CHAT)]);
        // In one frame, and then one by one.
        player.write(&letter.to_string().repeat(count - 2));
        for _ in 0..9 {
            player.write(&letter.to_string());
        }
        // In the middle, nothing that was there makes room.
        player.key(Key::Home);
        player.write("zzzz");
        player.key(Key::Enter);
        let whole = letter.to_string().repeat(count);
        assert_eq!(player.did(), [said("team", &whole)]);
    }
    let mut player = Player::new(&[("a", CHAT)]);
    player.write(&("a".to_string() + &"é".repeat(99)));
    player.key(Key::Home);
    player.write("éé");
    player.key(Key::Enter);
    let cut = "a".to_string() + &"é".repeat(99);
    assert_eq!(player.did(), [said("team", &cut)], "one byte is no letter");
}

#[test]
fn the_caret_stays_when_there_is_no_space_for_more() {
    let mut player = Player::new(&[("a", CHAT)]);
    player.write(&"é".repeat(100));
    player.key(Key::Home);
    for _ in 0..3 {
        player.write("é");
    }
    // Nothing is before the caret.
    player.write("\u{8}");
    player.key(Key::Enter);
    assert_eq!(player.did(), [said("team", &"é".repeat(100))]);
}

/// A window in which someone writes with an input method.
struct Composes;

impl Window for Composes {
    fn target(&self) -> Target {
        unreachable!()
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
    fn composing(&self) -> Option<Composing> {
        Some(Composing {
            text: "ni".into(),
            active: None,
        })
    }
}

#[test]
fn the_hint_makes_room_for_an_input_method() {
    let [[hint, composed], [empty, alone]] = ["text = 'Write', ", ""].map(|hint| {
        let file = format!("[[panels]]\nparts = [{{ {hint}kind = 'say' }}]");
        let mut player = Player::new(&[("a", &file)]);
        let before = player.drawn();
        player.ui.exchange(&mut Composes);
        // The letters have other places in the texture, but there are as many.
        [before, player.drawn()].map(|drawn| drawn.matches("position").count())
    });
    assert!(hint > empty);
    assert_eq!(composed, alone);
}

const LIST: &str = "[[panels]]
    width = 300
    [[panels.parts]]
    kind = 'players'
    columns = ['name', 'points', 'ready', 'delay']
    titles = ['Name', 'Points', 'Ready', 'ms']
    sort = 'points'
    does = 'mute'
    empty = 'Nobody'";

fn people() -> Vec<ListedPlayer> {
    let with = |mut player: ListedPlayer, points: Option<f64>| {
        player.columns = points
            .map(|points| ("points".to_string(), Shown::Number(points)))
            .into_iter()
            .chain([("ready".to_string(), Shown::Bool(player.number == 4))])
            .collect();
        player.delay = (player.number == 4).then_some(0.0424);
        player
    };
    let mut people = vec![
        with(listed(1, "Stranger"), None),
        with(listed(2, "bea Stranger"), Some(-3.0)),
        with(listed(3, "Cid Stranger"), Some(7.5)),
        with(listed(4, "Ann Stranger with a long name"), Some(-3.0)),
        with(listed(5, "You Stranger"), Some(100.0)),
    ];
    people[4].is_you = true;
    people
}

#[test]
fn a_list_of_players_is_sorted_and_mutes_others() {
    for by in ALL {
        let mut player = Player::new(&[("a", LIST)]);
        assert_eq!(player.ui.focus(), None, "nobody is there");
        player.game.players = people();
        player.frame();
        player.frame();
        // By points, then by name. Nobody can choose themselves.
        let mut order = Vec::new();
        for _ in 0..4 {
            order.push(player.ui.focus().unwrap().to_string());
            player.key(Key::Tab);
        }
        let expected = [3, 4, 2, 1].map(|number| format!("menu a 0 0 {number}"));
        assert_eq!(order, expected);

        player.find(by, "menu a 0 0 2");
        player.choose(by);
        assert_eq!(player.did(), [muted(2, true)]);
        player.game.players[1].is_muted = true;
        player.choose(by);
        assert_eq!(player.did(), [muted(2, false)]);
    }
}

#[test]
fn people_see_who_is_muted_and_who_they_are() {
    let plain = LIST.replace("does = 'mute'", "");
    let mut player = Player::new(&[("a", &plain)]);
    player.game.players = people();
    player.frame();
    assert_eq!(player.ui.focus(), None, "nobody can be chosen");
    let usual = player.drawn();
    player.game.players[1].is_muted = true;
    assert_ne!(player.drawn(), usual);
    player.game.players[1].is_muted = false;
    player.game.players[4].is_you = false;
    assert_ne!(player.drawn(), usual);
    player.game.players[4].is_you = true;
    assert_eq!(player.drawn(), usual);

    // Nothing else makes a row higher, whatever a stranger is called.
    let height = |player: &mut Player| {
        let drawn = player.ui.begin(SIZE, 1.0);
        player.menus.draw(&mut player.ui, drawn, &player.game);
        let overlay = player.ui.finish(player.renderer.as_mut()).unwrap();
        let sides = overlay.vertices.iter().map(|vertex| vertex.position[1]);
        sides.fold(0.0, f32::max)
    };
    let before = height(&mut player);
    for name in ["W W W W W W W W W W W W W W W W", "ال اسم ال اسم ال", "i"] {
        player.game.players[1].name = PlayerName::new(name).unwrap();
        assert_eq!(height(&mut player), before, "{name}");
    }
}

#[test]
fn what_is_new_in_a_menu_is_checked_and_translated() {
    let file = "[[panels]]
        parts = [
            { kind = 'say', text = 'Hint', does = 'open b' },
            { kind = 'players', columns = ['name'], titles = ['Who'], empty = 'None' },
            { kind = 'address', text = 'Where' },
            { kind = 'servers', columns = ['map'], titles = ['Map'], does = 'join', empty = 'No' },
        ]";
    let menu = menu(file);
    assert_eq!(
        menu.texts(),
        [
            (3, "Hint"),
            (4, "Who"),
            (4, "None"),
            (5, "Where"),
            (6, "Map"),
            (6, "No")
        ]
    );
    assert_eq!(menu.needs(), [(Some(3), Needed::Menu("b"))]);
    for kind in ["kind = 'players'", "kind = 'servers', does = 'join'"] {
        let list = format!("{{ {kind}, columns = ['name'] }},").repeat(5);
        let error = Menu::read(format!("[[panels]]\nparts = [{list}]").as_bytes()).unwrap_err();
        assert!(error.to_string().contains("at most 4"), "{error}");
    }
}

const SERVERS: &str = "[[panels]]
    width = 400
    [[panels.parts]]
    kind = 'servers'
    columns = ['name', 'map', 'players', 'delay', 'state', 'favorite']
    titles = ['Name', 'Map', 'Players', 'ms', 'State', 'Favorite']
    does = 'join'
    empty = 'None'";

/// Found nearby, with the address 192.0.2.`number`:27500.
fn server(number: u8, name: &str) -> Server {
    Server {
        address: format!("192.0.2.{number}:27500"),
        name: name.into(),
        game: "Stranger's game".into(),
        map: "Stranger's map".into(),
        players: Some([3, 16]),
        delay: Some(Duration::from_millis(number.into())),
        state: "Has a password".into(),
        can_join: true,
        is_favorite: false,
        is_recent: false,
        is_nearby: true,
        is_same_game: true,
    }
}

fn row(number: u8) -> String {
    format!("menu a 0 0 192.0.2.{number}:27500")
}

impl Player {
    fn with_servers(file: &str, servers: Vec<Server>) -> Self {
        let mut player = Self::new(&[("a", file)]);
        player.game.servers = servers;
        // The first one gets the focus in the frame after it is there.
        player.frame();
        player.frame();
        player
    }

    /// The ids of all that can be chosen.
    fn choices(&mut self) -> Vec<String> {
        let mut choices: Vec<String> = Vec::new();
        while let Some(id) = self.ui.focus().map(String::from)
            && !choices.contains(&id)
        {
            choices.push(id);
            self.key(Key::Tab);
        }
        choices
    }
}

#[test]
fn people_join_a_server_that_they_choose() {
    let old = Server {
        can_join: false,
        ..server(2, "Stranger's old one")
    };
    let servers = vec![server(3, "Stranger's"), old, server(1, "")];
    for by in ALL {
        let mut player = Player::with_servers(SERVERS, servers.clone());
        assert!(player.menus.shows_servers());
        assert_eq!(player.choices(), [row(3), row(1)]);
        player.find(by, &row(1));
        player.choose(by);
        assert_eq!(player.asked(), ["join 192.0.2.1:27500"]);
        // The focus stays on it when the order changes.
        player.game.servers.reverse();
        player.frame();
        assert_eq!(player.ui.focus(), Some(&*row(1)));
    }
    let mut player = Player::new(&[("a", CHAT), ("b", SERVERS)]);
    assert!(!player.menus.shows_servers());
    player.menus.handle(&"open b".parse().unwrap());
    assert!(player.menus.shows_servers());
}

#[test]
fn people_choose_their_favorites() {
    let file = SERVERS.replace("'join'", "'favorite'");
    // Also one that they can't join now.
    let old = Server {
        can_join: false,
        ..server(1, "Stranger's")
    };
    for by in ALL {
        let mut player = Player::with_servers(&file, vec![server(2, ""), old.clone()]);
        player.find(by, &row(1));
        for is_favorite in [true, false] {
            let before = player.drawn();
            player.choose(by);
            let address = old.address.clone();
            let did = Did::Favored {
                address,
                is_favorite,
            };
            assert_eq!(player.did(), [did]);
            player.game.servers[1].is_favorite = is_favorite;
            assert_ne!(player.drawn(), before, "people see it");
        }
    }
}

#[test]
fn a_list_shows_only_the_servers_that_it_is_for() {
    let with = |number, [is_favorite, is_recent, is_nearby, is_same_game]: [bool; 4]| Server {
        is_favorite,
        is_recent,
        is_nearby,
        is_same_game,
        ..server(number, "Stranger's")
    };
    let servers = vec![
        with(1, [false, false, true, true]),
        with(2, [false, true, false, true]),
        with(3, [true, false, false, true]),
        with(4, [true, false, true, true]),
        with(5, [false, false, true, false]),
        with(6, [false, false, false, true]),
    ];
    for (settings, expected) in [
        ("", &[1, 2, 3, 4][..]),
        ("other_games = true", &[1, 2, 3, 4, 5]),
        ("shows = ['nearby']", &[1, 4]),
        ("shows = ['recent', 'favorites']", &[2, 3, 4]),
        ("shows = ['nearby']\nother_games = true", &[1, 4, 5]),
    ] {
        let file = format!("{SERVERS}\n{settings}");
        let mut player = Player::with_servers(&file, servers.clone());
        let expected: Vec<_> = expected.iter().map(|number| row(*number)).collect();
        assert_eq!(player.choices(), expected, "{settings}");
    }
}

#[test]
fn what_a_server_says_stays_in_its_cell() {
    let mut player = Player::with_servers(SERVERS, vec![server(1, "x"), server(2, "y")]);
    let mut drawn = |change: &dyn Fn(&mut Server)| {
        player.game.servers[0] = server(1, "x");
        change(&mut player.game.servers[0]);
        player.drawn()
    };
    // The same as without the characters that could disturb others.
    let plain = drawn(&|server| server.name = "one two".into());
    let hostile = drawn(&|server| server.name = "\u{202e}one\ntwo\u{2066}\u{7}".into());
    assert_eq!(plain, hostile);
    let plain = drawn(&|server| server.map = "one two".into());
    let hostile = drawn(&|server| server.map = "one\u{2029}two\u{202e}".into());
    assert_eq!(plain, hostile);
    // Without a name, people see the address.
    let nameless = drawn(&|server| server.name = " \n ".into());
    assert_eq!(
        nameless,
        drawn(&|server| server.name = server.address.clone())
    );

    // Whatever it is called, everything stays where it was, or is cut off.
    let mut bounds = |name: &str| {
        player.game.servers[0].name = name.into();
        let screen = player.ui.begin(SIZE, 1.0);
        player.menus.draw(&mut player.ui, screen, &player.game);
        let overlay = player.ui.finish(player.renderer.as_mut()).unwrap();
        let corners = overlay.vertices.iter().map(|vertex| vertex.position);
        corners.fold([0.0_f32; 2], |[x, y], [a, b]| [x.max(a), y.max(b)])
    };
    let usual = bounds("x");
    for name in ["W W ".repeat(16), "ال اسم ".repeat(9), "\n".repeat(64)] {
        assert_eq!(bounds(&name), usual, "{name}");
    }
}

#[test]
fn people_join_an_address() {
    let file = "[[panels]]
        parts = [
            { kind = 'button', text = 'Back', does = 'back' },
            { kind = 'address', text = 'Address' },
        ]";
    let mut player = Player::new(&[("a", file)]);
    assert_eq!(player.ui.focus(), Some("menu a 0 0"), "not the field");
    player.find(By::Keyboard, "menu a 0 1");
    for nothing in ["", "  "] {
        player.write(nothing);
        player.key(Key::Enter);
        assert_eq!(player.did(), []);
    }
    player.write("192.0.2.1 :27500");
    player.key(Key::Enter);
    assert_eq!(player.did(), [Did::WrongAddress]);
    // It is still there to be corrected, up to the space.
    for _ in 0..7 {
        player.write("\u{8}");
    }
    player.write(":27501 ");
    player.key(Key::Enter);
    assert_eq!(player.asked(), ["join 192.0.2.1:27501"]);
    // And now the field is empty.
    player.write(&"a".repeat(500));
    player.key(Key::Enter);
    assert_eq!(player.asked(), [format!("join {}", "a".repeat(400))]);
}
