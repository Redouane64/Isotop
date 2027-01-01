// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Text fields with selection, a clipboard and an input method.

use glam::{Vec2, vec2};
use platform_api::{Composing, ControllerButton, Event, Key, MouseButton, Window};
use render_api::{Renderer, Target};
use std::time::{Duration, Instant};
use ui::{Rect, TextStyle, Ui};

const FIELD: Rect = Rect {
    min: vec2(100.0, 60.0),
    max: vec2(280.0, 90.0),
};
const SCALE: f32 = 1.5;

#[derive(Default)]
struct Desktop {
    clipboard: Option<String>,
    composing: Option<Composing>,
    caret: Option<[f32; 4]>,
}

impl Window for Desktop {
    fn target(&self) -> Target {
        unreachable!()
    }
    fn scale(&self) -> f32 {
        SCALE
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
    fn clipboard(&mut self) -> Option<String> {
        self.clipboard.clone()
    }
    fn set_clipboard(&mut self, text: &str) {
        self.clipboard = Some(text.into());
    }
    fn set_caret(&mut self, place: Option<[f32; 4]>) {
        self.caret = place;
    }
    fn composing(&self) -> Option<Composing> {
        // Real windows forget it without a caret.
        self.composing.clone().filter(|_| self.caret.is_some())
    }
}

struct Person {
    ui: Ui,
    renderer: Box<dyn Renderer>,
    window: Desktop,
    text: String,
    max_chars: usize,
    is_shown: bool,
}

impl Person {
    /// At a field with this text and the caret at its end.
    fn at(text: &str) -> Self {
        let target = Target::Offscreen {
            width: 960,
            height: 540,
        };
        let mut person = Self {
            ui: Ui::new(),
            renderer: (render_soft::BACKEND.create)(target).unwrap(),
            window: Desktop::default(),
            text: text.into(),
            max_chars: 40,
            is_shown: true,
        };
        person.frame();
        person.frame();
        person
    }

    /// Returns how many corners the shapes in it have.
    fn frame(&mut self) -> usize {
        self.ui.exchange(&mut self.window);
        self.ui.begin([960, 540], SCALE);
        if self.is_shown {
            self.ui
                .text_field("field", FIELD, &mut self.text, self.max_chars);
        }
        let overlay = self.ui.finish(self.renderer.as_mut()).unwrap();
        overlay.vertices.len()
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

    fn with_shift(&mut self, keys: &[Key]) {
        let shift = |pressed| Event::Key {
            key: Key::Shift,
            pressed,
        };
        self.send(&[shift(true)]);
        keys.iter().for_each(|&key| self.press(key));
        self.send(&[shift(false)]);
    }

    fn write(&mut self, text: &str) {
        let typed: Vec<_> = text.chars().map(Event::Typed).collect();
        self.send(&typed);
    }

    fn shortcut(&mut self, letter: char) {
        self.send(&[Event::Shortcut(letter)]);
    }

    fn point(&mut self, at: Vec2) {
        let Vec2 { x, y } = at * SCALE;
        self.send(&[Event::PointerMoved { x, y }]);
    }

    fn mouse(&mut self, pressed: bool) {
        let button = MouseButton::Left;
        self.send(&[Event::MouseButton { button, pressed }]);
    }

    fn copied(&mut self) -> String {
        self.window.clipboard = None;
        self.shortcut('C');
        self.frame();
        self.window.clipboard.take().unwrap_or_default()
    }

    fn compose(&mut self, text: &str, active: std::ops::Range<usize>) {
        self.window.composing = Some(Composing {
            text: text.into(),
            active: Some(active),
        });
        self.frame();
    }
}

#[test]
fn keys_move_the_caret_and_select() {
    let mut person = Person::at("abcd");
    person.press(Key::Home);
    person.write("1");
    person.press(Key::Delete);
    assert_eq!(person.text, "1bcd");
    person.press(Key::End);
    person.write("2");
    person.press(Key::Delete);
    assert_eq!(person.text, "1bcd2");
    // Without Shift, the caret goes to the end of what is selected.
    person.with_shift(&[Key::Left, Key::Left]);
    assert_eq!(person.copied(), "d2");
    person.press(Key::Left);
    person.write("-");
    assert_eq!(person.text, "1bc-d2");
    person.with_shift(&[Key::Home, Key::Right]);
    assert_eq!(person.copied(), "bc-");
    person.press(Key::Right);
    person.write("+");
    assert_eq!(person.text, "1bc-+d2");
    // What is typed or deleted takes the place of what is selected.
    person.with_shift(&[Key::End]);
    person.write("xy");
    assert_eq!(person.text, "1bc-+xy");
    person.with_shift(&[Key::Left]);
    person.press(Key::Delete);
    person.with_shift(&[Key::Left]);
    person.write("\u{8}");
    assert_eq!(person.text, "1bc-+");
    person.shortcut('A');
    person.write("é");
    assert_eq!(person.text, "é");
    // A letter with its mark is one.
    person.text = "e\u{301}x".into();
    person.press(Key::Home);
    person.press(Key::Delete);
    assert_eq!(person.text, "x");
}

#[test]
fn held_keys_repeat() {
    let mut person = Person::at("abcdefghijklmnop");
    person.press(Key::Home);
    let mut now = Duration::ZERO;
    let mut hold = |person: &mut Person, key| {
        person.send(&[Event::Key { key, pressed: true }]);
        for _ in 0..40 {
            now += Duration::from_millis(20);
            person.ui.repeat(now);
            person.frame();
        }
        person.send(&[Event::Key {
            key,
            pressed: false,
        }]);
    };
    hold(&mut person, Key::Delete);
    let left = person.text.len();
    assert!((5..13).contains(&left), "{left}");
    hold(&mut person, Key::Right);
    person.write("-");
    let at = person.text.find('-').unwrap();
    assert!((3..13).contains(&at), "{at}");
}

#[test]
fn the_mouse_selects() {
    let mut person = Person::at("abcdef");
    let middle = (FIELD.min.y + FIELD.max.y) / 2.0;
    person.point(vec2(FIELD.max.x - 1.0, middle));
    person.mouse(true);
    // Beside the field, it goes on.
    person.point(vec2(5.0, middle + 100.0));
    person.mouse(false);
    assert_eq!(person.copied(), "abcdef");
    // A click selects nothing, and puts the caret there.
    let style = TextStyle::default();
    let width = person.ui.measure("abc", &style, f32::INFINITY).x;
    let click = |person: &mut Person, x| {
        person.point(vec2(FIELD.min.x + 8.0 + x, middle));
        person.mouse(true);
        person.mouse(false);
    };
    click(&mut person, width);
    assert_eq!(person.copied(), "");
    person.write("-");
    assert_eq!(person.text, "abc-def");
    // With Shift, it selects up to there.
    let key = Key::Shift;
    person.send(&[Event::Key { key, pressed: true }]);
    click(&mut person, 0.0);
    person.send(&[Event::Key {
        key,
        pressed: false,
    }]);
    assert_eq!(person.copied(), "abc-");
}

#[test]
fn a_long_text_moves_only_to_keep_the_caret_in_sight() {
    let mut person = Person::at(&"m".repeat(40));
    person.frame();
    let place = |person: &Person| person.window.caret.unwrap()[0] / SCALE;
    let is_inside = |x: f32| (FIELD.min.x..FIELD.max.x).contains(&x);
    let at_end = place(&person);
    assert!(is_inside(at_end));
    person.press(Key::Left);
    person.frame();
    assert!(place(&person) < at_end - 2.0, "the text stays");
    for _ in 0..20 {
        person.press(Key::Left);
    }
    person.frame();
    assert!(is_inside(place(&person)));
    person.press(Key::Home);
    person.frame();
    assert!((place(&person) - FIELD.min.x - 8.0).abs() < 1.0);
}

#[test]
fn text_is_copied_cut_and_pasted() {
    let mut person = Person::at("abc");
    person.shortcut('C');
    person.frame();
    assert_eq!(person.window.clipboard, None, "nothing is selected");
    person.with_shift(&[Key::Left]);
    person.shortcut('X');
    assert_eq!(person.text, "ab");
    person.frame();
    assert_eq!(person.window.clipboard.as_deref(), Some("c"));
    person.press(Key::Home);
    person.shortcut('V');
    person.shortcut('V');
    assert_eq!(person.text, "ccab");
    // All in one frame.
    person.send(&['A', 'X', 'V', 'V'].map(Event::Shortcut));
    assert_eq!(person.text, "ccabccab");
    // It takes the place of what is selected, and stops when there is no more space.
    person.frame();
    person.max_chars = 10;
    person.window.clipboard = Some("0123456".into());
    person.with_shift(&[Key::Left, Key::Left]);
    person.shortcut('V');
    assert_eq!(person.text, "ccabcc0123");
    person.window.clipboard = None;
    person.shortcut('A');
    person.shortcut('V');
    assert_eq!(person.text, "ccabcc0123");
}

#[test]
fn pasted_text_is_safe_whatever_it_is() {
    let mut person = Person::at("");
    person.window.clipboard = Some("\r\na\r\nb\t\u{0}\u{1b}[1m\u{202e}c\u{2069}\n".into());
    person.shortcut('V');
    assert_eq!(person.text, "a b [1mc");
    for (huge, left) in [("ab", 40), ("\u{0}", 0), ("\u{301}", 3)] {
        person.text.clear();
        person.window.clipboard = Some(huge.repeat(10_000_000));
        let start = Instant::now();
        person.shortcut('V');
        assert_eq!(person.text.chars().count(), left);
        assert!(start.elapsed().as_secs() < 5);
    }
}

#[test]
fn an_input_method_composes_at_the_caret() {
    let mut person = Person::at("ab");
    let corners = person.frame();
    person.press(Key::Left);
    person.frame();
    let before = person.window.caret.unwrap();
    person.compose("ni", 2..2);
    assert_eq!(person.text, "ab", "it isn't part of the text yet");
    assert!(person.frame() > corners, "but people see it");
    let after = person.window.caret.unwrap();
    assert!(after[0] > before[0] && after[1] == before[1]);
    // Finished.
    person.window.composing = None;
    person.write("你");
    assert_eq!(person.text, "a你b");
    // It replaces what is selected only when it is finished.
    person.shortcut('A');
    person.compose("にほん", 0..9);
    person.window.composing = None;
    person.frame();
    assert_eq!(person.text, "a你b");
    person.write("日本");
    assert_eq!(person.text, "日本");
    // Nonsense and long texts do no harm.
    person.compose("にほん", 1..100);
    person.compose(&"\u{202e}に\n".repeat(10_000), 5..5);
    // Without a text field, input methods would take keys away from the game.
    person.is_shown = false;
    person.frame();
    person.frame();
    assert_eq!(person.window.caret, None);
}

#[test]
fn a_composition_stays_where_it_began() {
    let mut person = Person::at("");
    person.frame();
    let other = Rect::new(vec2(100.0, 120.0), vec2(180.0, 30.0));
    let frame = |person: &mut Person, focus: Option<&str>| {
        person.ui.exchange(&mut person.window);
        if let Some(id) = focus {
            person.ui.set_focus(id);
        }
        person.ui.begin([960, 540], SCALE);
        let mut text = String::new();
        person.ui.text_field("field", FIELD, &mut person.text, 40);
        person.ui.text_field("other", other, &mut text, 40);
        let overlay = person.ui.finish(person.renderer.as_mut()).unwrap();
        overlay.vertices.len()
    };
    let empty = frame(&mut person, None);
    person.window.composing = Some(Composing {
        text: "ni".into(),
        active: Some(2..2),
    });
    assert!(frame(&mut person, None) > empty);
    assert_eq!(frame(&mut person, Some("other")), empty);
    // The window hears of it, and then input methods work in the other one.
    frame(&mut person, None);
    assert_eq!(person.window.caret, None);
    person.window.composing = None;
    frame(&mut person, None);
    assert!(person.window.caret.unwrap()[1] > FIELD.max.y * SCALE);
}

#[test]
fn a_press_elsewhere_selects_nothing() {
    let mut person = Person::at("abc");
    let button = Rect::new(vec2(100.0, 120.0), vec2(180.0, 30.0));
    let frame = |person: &mut Person| {
        person.ui.begin([960, 540], SCALE);
        if person.ui.button("chat", button, "Chat") {
            person.ui.set_focus("field");
        }
        let (field, text) = (FIELD, &mut person.text);
        person.ui.text_field("field", field, text, 40);
        person.ui.finish(person.renderer.as_mut()).unwrap();
    };
    frame(&mut person);
    let (x, y) = (105.0 * SCALE, 125.0 * SCALE);
    let button = MouseButton::Left;
    for event in [
        Event::PointerMoved { x, y },
        Event::MouseButton {
            button,
            pressed: true,
        },
        Event::MouseButton {
            button,
            pressed: false,
        },
        Event::Typed('d'),
    ] {
        person.ui.event(&event);
        frame(&mut person);
    }
    assert_eq!(person.text, "abcd");
}

#[test]
fn other_things_with_the_focus_ignore_shortcuts() {
    let mut person = Person::at("a");
    person.is_shown = false;
    person.frame();
    let mut steps = |event: Event| {
        person.ui.event(&event);
        person.ui.begin([960, 540], 1.0);
        let (_, steps) = person.ui.interact_steps("slider", FIELD);
        person.ui.finish(person.renderer.as_mut()).unwrap();
        steps
    };
    steps(Event::FocusLost);
    steps(Event::FocusLost);
    let pad = |button| Event::Controller {
        button,
        pressed: true,
    };
    let key = |key| Event::Key { key, pressed: true };
    assert_eq!(steps(Event::Shortcut('V')), 0);
    assert_eq!(steps(key(Key::Home)), 0);
    assert_eq!(steps(key(Key::Left)), -1);
    assert_eq!(steps(pad(ControllerButton::Right)), 1);
}

#[test]
fn a_label_that_is_too_long_goes_on_in_another_line_or_shrinks() {
    let mut ui = Ui::new();
    ui.begin([960, 540], 1.0);
    let style = TextStyle::default();
    let line = ui.measure("a", &style, 1000.0).y;
    let long = "Continue the game from the last save";
    assert_eq!(ui.fit(vec2(400.0, line), long, &style), style);
    assert_eq!(ui.fit(vec2(160.0, 2.0 * line), long, &style), style);
    let small = ui.fit(vec2(200.0, line), long, &style);
    assert!(small.size < style.size && small.size >= style.size / 2.0);
    assert!(ui.measure(long, &small, 200.0).y <= line);
    // It ends, even where nothing fits.
    assert_eq!(ui.fit(Vec2::ZERO, long, &style).size, style.size / 2.0);
}
