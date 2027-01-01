// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A menu that a person uses with the mouse, the keyboard or a controller alone.

use glam::{Vec2, vec2};
use platform_api::{ControllerButton, ControllerStick, Event, Key, MouseButton};
use render_api::{Renderer, Target};
use std::time::Duration;
use ui::{Rect, Ui};

struct Menu {
    ui: Ui,
    renderer: Box<dyn Renderer>,
    scale: f32,
    name: String,
    /// What was chosen, in order.
    chosen: Vec<&'static str>,
    has_play: bool,
}

const PLAY: Vec2 = vec2(100.0, 20.0);
const NAME: Vec2 = vec2(100.0, 60.0);
const QUIT: Vec2 = vec2(100.0, 100.0);
/// Beside "quit".
const HELP: Vec2 = vec2(300.0, 100.0);

impl Menu {
    fn new() -> Self {
        let target = Target::Offscreen {
            width: 960,
            height: 540,
        };
        let mut menu = Self {
            ui: Ui::new(),
            renderer: (render_soft::BACKEND.create)(target).unwrap(),
            scale: 1.0,
            name: "ab".into(),
            chosen: Vec::new(),
            has_play: true,
        };
        menu.frame();
        menu
    }

    fn frame(&mut self) {
        self.ui.begin([960, 540], self.scale);
        let rect = |at| Rect::new(at, vec2(180.0, 30.0));
        if self.has_play && self.ui.button("play", rect(PLAY), "Play") {
            self.chosen.push("play");
        }
        if self.ui.text_field("name", rect(NAME), &mut self.name, 5) {
            self.chosen.push("name");
        }
        for (id, at) in [("quit", QUIT), ("help", HELP)] {
            if self.ui.button(id, rect(at), id) {
                self.chosen.push(id);
            }
        }
        if self.ui.is_back() {
            self.chosen.push("back");
        }
        self.ui.finish(self.renderer.as_mut()).unwrap();
    }

    fn send(&mut self, events: &[Event]) {
        for event in events {
            self.ui.event(event);
        }
        self.frame();
    }

    fn press(&mut self, key: Key) {
        self.send(&[true, false].map(|pressed| Event::Key { key, pressed }));
    }

    fn controller(&mut self, button: ControllerButton) {
        self.send(&[true, false].map(|pressed| Event::Controller { button, pressed }));
    }

    fn point(&mut self, at: Vec2) {
        let Vec2 { x, y } = (at + 5.0) * self.scale;
        self.send(&[Event::PointerMoved { x, y }]);
    }

    fn mouse(&mut self, pressed: bool) {
        let button = MouseButton::Left;
        self.send(&[Event::MouseButton { button, pressed }]);
    }

    fn write(&mut self, text: &str) {
        let typed: Vec<_> = text.chars().map(Event::Typed).collect();
        self.send(&typed);
    }

    /// What was chosen since the last call.
    fn chosen(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.chosen)
    }
}

#[test]
fn a_menu_works_with_the_mouse_alone() {
    for scale in [1.0, 1.5] {
        let mut menu = Menu::new();
        menu.scale = scale;
        menu.frame();
        menu.point(QUIT);
        assert!(menu.chosen().is_empty());
        menu.mouse(true);
        assert!(menu.chosen().is_empty());
        menu.mouse(false);
        assert_eq!(menu.chosen(), ["quit"]);
        menu.frame();
        assert!(menu.chosen().is_empty(), "only once");
        // Letting go somewhere else changes nothing.
        menu.mouse(true);
        menu.point(PLAY);
        menu.mouse(false);
        menu.point(vec2(600.0, 300.0));
        menu.mouse(true);
        menu.mouse(false);
        assert!(menu.chosen().is_empty());
    }
}

#[test]
fn a_menu_works_with_the_keyboard_alone() {
    let mut menu = Menu::new();
    menu.press(Key::Enter);
    assert_eq!(menu.chosen(), ["play"], "the first one has the focus");
    menu.press(Key::Down);
    menu.press(Key::Enter);
    menu.press(Key::Down);
    menu.press(Key::Space);
    menu.press(Key::Right);
    menu.press(Key::Enter);
    menu.press(Key::Right);
    menu.press(Key::Left);
    menu.press(Key::Enter);
    menu.press(Key::Escape);
    assert_eq!(menu.chosen(), ["name", "quit", "help", "quit", "back"]);
    // Tab goes around, and back with Shift.
    menu.press(Key::Tab);
    menu.press(Key::Tab);
    menu.press(Key::Enter);
    let shift = |pressed| Event::Key {
        key: Key::Shift,
        pressed,
    };
    menu.send(&[shift(true)]);
    menu.press(Key::Tab);
    menu.send(&[shift(false)]);
    menu.press(Key::Enter);
    assert_eq!(menu.chosen(), ["play", "help"]);
}

#[test]
fn a_menu_works_with_a_controller_alone() {
    use ControllerButton::*;
    let mut menu = Menu::new();
    for button in [South, Down, Down, South, Right, South, Up, Up, South, East] {
        menu.controller(button);
    }
    let chosen = menu.chosen();
    assert_eq!(chosen, ["play", "quit", "help", "play", "back"]);
}

#[test]
fn a_stick_moves_the_focus_and_goes_on_while_it_is_held() {
    let mut menu = Menu::new();
    let mut push = |x, y, millis| {
        let stick = ControllerStick::Left;
        menu.ui.repeat(Duration::from_millis(millis));
        menu.send(&[Event::ControllerStick { stick, x, y }]);
        menu.controller(ControllerButton::South);
        menu.chosen().pop().unwrap()
    };
    assert_eq!(push(0.1, 0.5, 1000), "play");
    // The hand shakes a little.
    assert_eq!(push(0.1, 0.7, 1000), "name");
    assert_eq!(push(0.2, 0.5, 1010), "name");
    assert_eq!(push(0.1, 0.8, 1300), "name");
    assert_eq!(push(0.1, 0.8, 1500), "quit");
    assert_eq!(push(1.0, 0.1, 1510), "help");
    assert_eq!(push(-1.0, 0.1, 1520), "quit");
    assert_eq!(push(0.0, 0.0, 1530), "quit");
    assert_eq!(push(0.0, -1.0, 1540), "name");
    assert_eq!(push(0.0, -1.0, 1541), "name");
    assert_eq!(push(0.0, -1.0, 1950), "play");
}

#[test]
fn a_pointer_that_rests_leaves_the_focus_to_the_keys() {
    let mut menu = Menu::new();
    menu.point(QUIT);
    menu.press(Key::Right);
    menu.frame();
    menu.press(Key::Enter);
    assert_eq!(menu.chosen(), ["help"]);
}

#[test]
fn the_focus_moves_on_when_its_button_goes_away() {
    let mut menu = Menu::new();
    menu.has_play = false;
    menu.frame();
    menu.press(Key::Enter);
    assert_eq!(menu.chosen(), ["name"]);
    menu.ui.set_focus("help");
    menu.frame();
    menu.press(Key::Enter);
    assert_eq!(menu.chosen(), ["help"]);
}

#[test]
fn text_is_typed_where_the_caret_is() {
    let mut menu = Menu::new();
    menu.write("nobody listens");
    assert_eq!(menu.name, "ab");
    menu.point(NAME + vec2(150.0, 0.0));
    menu.mouse(true);
    menu.mouse(false);
    menu.write("c d");
    assert_eq!(menu.name, "abc d");
    menu.write("too long");
    assert_eq!(menu.name, "abc d");
    assert!(menu.chosen().is_empty(), "neither a click nor a space");
    menu.press(Key::Left);
    menu.press(Key::Left);
    menu.write("\u{8}\u{8}ж");
    assert_eq!(menu.name, "aж d");
    for _ in 0..9 {
        menu.press(Key::Left);
    }
    menu.write("\u{8}س");
    assert_eq!(menu.name, "سaж d");
    // Over a letter and its mark at once.
    menu.name = "e\u{301}x".into();
    menu.press(Key::Right);
    menu.press(Key::Left);
    menu.press(Key::Right);
    menu.press(Key::Right);
    menu.write("\u{8}y");
    assert_eq!(menu.name, "e\u{301}y");
    // The game empties it, as a console does after Enter.
    menu.press(Key::Enter);
    menu.name.clear();
    menu.write("z");
    assert_eq!(menu.name, "z");
    assert_eq!(menu.chosen(), ["name"]);
}

#[test]
fn a_held_arrow_goes_on_until_it_is_released() {
    let direction = |button, pressed| Event::Controller { button, pressed };
    let mut menu = Menu::new();
    let mut now = Duration::ZERO;
    let mut wait = |menu: &mut Menu, frames| {
        for _ in 0..frames {
            now += Duration::from_millis(20);
            menu.ui.repeat(now);
            menu.frame();
        }
    };
    menu.send(&[direction(ControllerButton::Down, true)]);
    wait(&mut menu, 10);
    assert_eq!(menu.ui.focus(), Some("name"));
    wait(&mut menu, 40);
    assert_eq!(menu.ui.focus(), Some("quit"), "it stays at the end");
    // Another arrow takes over, and the end of the first one changes nothing.
    menu.send(&[
        direction(ControllerButton::Up, true),
        direction(ControllerButton::Down, false),
    ]);
    wait(&mut menu, 40);
    assert_eq!(menu.ui.focus(), Some("play"));
    menu.send(&[
        direction(ControllerButton::Up, false),
        direction(ControllerButton::Down, true),
        Event::FocusLost,
    ]);
    wait(&mut menu, 40);
    assert_eq!(menu.ui.focus(), Some("name"));
}
