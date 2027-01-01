// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Writes, turns and chooses values in a table, without a window.

use editor_api::egui::{
    Context, Event, FontDefinitions, FontFamily, Id, Key, Modifiers, MouseWheelSource,
    MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, ScrollArea, Shape, TouchPhase, pos2,
    style::ScrollAnimation, vec2,
};
use editor_api::fields::{Change, Edit, Row, Table};
use editor_api::{Icon, Open};
use std::collections::BTreeMap;
use world::{Allows, Choice, EntityTypes, Meaning, Property, Role, Value};

const NAMES: [&str; 12] = [
    "bell", "door", "gate", "hall", "lamp", "lift", "pit", "ramp", "roof", "stair", "train", "well",
];

fn property(name: &str, default: impl Into<Value>, allow: impl FnOnce(&mut Allows)) -> Property {
    let mut allows = Allows::default();
    allow(&mut allows);
    Property {
        name: name.into(),
        description: format!("What {name} means"),
        default: default.into(),
        role: Role::Setting,
        shared: false,
        allows,
    }
}

fn properties() -> Vec<Property> {
    let choice = |name: &str, description: &str| Choice {
        name: name.into(),
        description: description.into(),
    };
    let mut links = property("target", "", |_| {});
    links.role = Role::Links;
    vec![
        property("speed", 2.0, |a| {
            (a.min, a.max, a.step) = (Some(0.0), Some(10.0), Some(0.5));
            a.unit = Some("m/s".into());
        }),
        property("move", glam::Vec3::ZERO, |_| {}),
        property("use", "", |a| {
            a.choices = vec![choice("", "Nobody can use it"), choice("hold", "Hold it")];
        }),
        property("open", false, |_| {}),
        links,
        property("follow", Value::Entity(None), |_| {}),
        property("tint", glam::Vec3::splat(255.0), |a| {
            a.meaning = Some(Meaning::Color)
        }),
        property("note", "", |_| {}),
    ]
}

struct Window {
    context: Context,
    table: Table,
    properties: Vec<Property>,
    /// What the map says.
    map: BTreeMap<String, String>,
    /// Whether the map doesn't take at once what is written.
    is_slow: bool,
    mixed: Vec<&'static str>,
    /// What happens without some values.
    automatic: BTreeMap<&'static str, &'static str>,
    time: f64,
    modifiers: Modifiers,
    height: f32,
    scrolled: f32,
    /// What the last frame shows.
    texts: Vec<(String, Rect)>,
}

impl Window {
    fn new() -> Self {
        let context = Context::default();
        let mut fonts = FontDefinitions::default();
        let usual = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(Icon::font(1.0).family, usual);
        context.set_fonts(fonts);
        context.all_styles_mut(|style| style.scroll_animation = ScrollAnimation::none());
        let mut window = Self {
            context,
            table: Table::default(),
            properties: properties(),
            map: BTreeMap::new(),
            is_slow: false,
            mixed: Vec::new(),
            automatic: BTreeMap::new(),
            time: 1.0,
            modifiers: Modifiers::NONE,
            height: 720.0,
            scrolled: 0.0,
            texts: Vec::new(),
        };
        window.frame(Vec::new());
        window
    }

    /// A tenth of a second.
    fn frame(&mut self, events: Vec<Event>) -> Vec<Edit> {
        self.time += 0.1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, self.height))),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let types = EntityTypes::default();
        let open = Open {
            folder: "",
            map_name: "",
            map: None,
            text: "",
            revision: "",
            entity_types: &types,
            groups: &[],
            library: &(),
            files: &(),
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        };
        let mut edits = Vec::new();
        let (table, scrolled) = (&mut self.table, &mut self.scrolled);
        let row = |property| {
            let property: &Property = property;
            Row {
                is_mixed: self.mixed.contains(&property.name.as_str()),
                names: NAMES.to_vec(),
                automatic: self.automatic.get(property.name.as_str()).copied(),
                ..Row::new(property, self.map.get(&property.name).map(String::as_str))
            }
        };
        let rows: Vec<Row> = self.properties.iter().map(row).collect();
        let mut output = self.context.run_ui(input, |ui| {
            let area = ScrollArea::vertical().show(ui, |ui| {
                edits.extend(table.show(ui, &open, "test", "First", &rows[..4]));
                edits.extend(table.show(ui, &open, "test", "Second", &rows[4..]));
            });
            *scrolled = area.state.unclamped_offset().y;
        });
        let texts = output.shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Text(text) => {
                let place = text.galley.rect.translate(text.pos.to_vec2());
                Some((text.galley.text().to_owned(), place))
            }
            _ => None,
        });
        self.texts = texts.collect();
        // Nothing draws it.
        output.textures_delta.clear();
        for edit in edits.iter().filter(|_| !self.is_slow) {
            match &edit.change {
                Change::Write(text) => drop(self.map.insert(edit.name.clone(), text.clone())),
                Change::Reset => drop(self.map.remove(&edit.name)),
                _ => {}
            }
        }
        edits
    }

    fn wait(&mut self, frames: usize) -> Vec<Edit> {
        (0..frames).flat_map(|_| self.frame(Vec::new())).collect()
    }

    fn key(&mut self, key: Key, pressed: bool) -> Vec<Edit> {
        let modifiers = self.modifiers;
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }])
    }

    fn press(&mut self, key: Key) -> Vec<Edit> {
        let mut edits = self.key(key, true);
        edits.extend(self.key(key, false));
        edits
    }

    fn write(&mut self, text: &str) -> Vec<Edit> {
        self.frame(vec![Event::Text(text.into())])
    }

    fn hold(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
        self.frame(vec![Event::ModifiersChanged(modifiers)]);
    }

    fn button(&self, pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: self.modifiers,
        }
    }

    fn click(&mut self, pos: Pos2) -> Vec<Edit> {
        // Longer ago than a double click.
        self.time += 1.0;
        let mut edits = self.frame(vec![Event::PointerMoved(pos)]);
        edits.extend(self.frame(vec![self.button(pos, true)]));
        edits.extend(self.frame(vec![self.button(pos, false)]));
        edits
    }

    fn wheel(&mut self, clicks: f32) -> Vec<Edit> {
        self.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, clicks * 50.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: self.modifiers,
        }])
    }

    fn id(name: &str, part: usize) -> Id {
        Id::unique(("test", "field", name, part))
    }

    fn place(&self, name: &str, part: usize) -> Rect {
        self.context
            .read_response(Self::id(name, part))
            .unwrap()
            .rect
    }

    fn focus(&mut self, name: &str, part: usize) {
        self.click(self.place(name, part).center());
        assert_eq!(self.focused(), Some(Self::id(name, part)), "{name}");
    }

    fn focused(&self) -> Option<Id> {
        self.context.memory(|memory| memory.focused())
    }

    /// The middle of a text. One in a list that is open comes before others.
    fn find(&self, text: &str) -> Option<Pos2> {
        let found = self.texts.iter().rev().find(|(other, _)| other == text);
        found.map(|(_, place)| place.center())
    }

    fn click_on(&mut self, text: &str) -> Vec<Edit> {
        let place = self.find(text);
        self.click(place.unwrap_or_else(|| panic!("no {text} in {:?}", self.texts)))
    }

    /// The control of a row that is no field.
    fn control(&self, name: &str) -> Pos2 {
        pos2(124.0, self.find(name).unwrap().y)
    }

    fn shown(&self, name: &str, part: usize) -> String {
        let place = self.place(name, part);
        let inside = |(_, text): &&(String, Rect)| place.contains(text.center());
        let mut found = self.texts.iter().filter(inside);
        let found = found.find(|(text, _)| !["", "m/s"].contains(&text.as_str()));
        found.map_or_else(String::new, |(text, _)| text.clone())
    }
}

fn edit(name: &str, change: Change) -> Edit {
    let name = name.into();
    Edit { name, change }
}

fn wrote(name: &str, text: &str) -> Vec<Edit> {
    vec![edit(name, Change::Write(text.into()))]
}

/// The texts that were tried, and what came last.
fn tried(edits: Vec<Edit>) -> (Vec<String>, Option<Change>) {
    let mut texts = Vec::new();
    let mut last = None;
    for edit in edits {
        assert_eq!(last, None, "nothing comes after the last one");
        match edit.change {
            Change::Try(text) => texts.push(text),
            other => last = Some(other),
        }
    }
    (texts, last)
}

fn done(texts: &[&str], last: &str) -> (Vec<String>, Option<Change>) {
    let texts = texts.iter().map(|text| text.to_string());
    (texts.collect(), Some(Change::Write(last.into())))
}

const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

#[test]
fn several_arrow_keys_become_one_edit() {
    let mut window = Window::new();
    window.focus("speed", 0);
    let mut edits = window.press(Key::ArrowUp);
    edits.extend(window.press(Key::ArrowUp));
    edits.extend(window.press(Key::ArrowDown));
    edits.extend(window.press(Key::ArrowUp));
    assert_eq!(window.shown("speed", 0), "3");
    edits.extend(window.wait(10));
    assert_eq!(tried(edits), done(&["2.5", "3", "2.5", "3"], "3"));
    assert_eq!(window.map["speed"], "3");
    assert!(window.focused().is_some(), "the focus is lost");
}

#[test]
fn an_arrow_key_that_is_held_repeats_and_stops_at_the_limit() {
    let mut window = Window::new();
    window.focus("speed", 0);
    let mut edits = window.key(Key::ArrowUp, true);
    edits.extend(window.wait(30));
    let (texts, last) = tried(edits);
    assert!(texts.len() > 10 && last.is_none(), "{texts:?} {last:?}");
    assert_eq!(texts.last().unwrap(), "10");
    let mut edits = window.key(Key::ArrowUp, false);
    edits.extend(window.wait(10));
    assert_eq!(tried(edits), done(&[], "10"));

    // Another window can get the release of the key.
    window.key(Key::ArrowDown, true);
    window.frame(vec![Event::PointerGone]);
    assert_eq!(tried(window.wait(20)), done(&[], "9.5"));
}

#[test]
fn shift_and_ctrl_change_the_step() {
    let mut window = Window::new();
    window.focus("speed", 0);
    window.hold(SHIFT);
    let mut edits = window.press(Key::ArrowUp);
    window.hold(CTRL);
    edits.extend(window.press(Key::ArrowUp));
    edits.extend(window.press(Key::ArrowDown));
    edits.extend(window.press(Key::ArrowDown));
    edits.extend(window.wait(10));
    assert_eq!(tried(edits), done(&["7", "7.05", "7", "6.95"], "6.95"));
}

#[test]
fn the_wheel_changes_only_the_field_with_the_focus() {
    let mut window = Window::new();
    window.height = 100.0;
    let speed = window.place("speed", 0).center();
    window.frame(vec![Event::PointerMoved(speed)]);
    window.wheel(-0.4);
    assert_eq!(window.wait(10), []);
    assert!(window.scrolled > 5.0, "the panel doesn't scroll");
    window.wheel(1.0);
    window.wait(10);
    assert_eq!(window.scrolled, 0.0);

    window.focus("speed", 0);
    let mut edits = window.wheel(1.0);
    edits.extend(window.wheel(1.0));
    // Fingers move less at once than a wheel.
    edits.extend(window.wheel(-0.5));
    edits.extend(window.wheel(-0.5));
    edits.extend(window.wait(10));
    assert_eq!(tried(edits), done(&["2.5", "3", "2.5"], "2.5"));
    assert_eq!(window.scrolled, 0.0);

    // Beside the field, it scrolls again.
    window.frame(vec![Event::PointerMoved(pos2(20.0, 40.0))]);
    window.wheel(-1.0);
    assert_eq!(window.wait(10), []);
    assert!(window.scrolled > 5.0);
}

#[test]
fn a_field_that_scrolls_under_the_pointer_stays_as_it_is() {
    let mut window = Window::new();
    window.height = 100.0;
    window.focus("move", 0);
    let place = window.place("move", 0);
    window.frame(vec![Event::PointerMoved(place.center() - vec2(0.0, 24.0))]);
    let mut edits = Vec::new();
    for _ in 0..6 {
        edits.extend(window.wheel(0.2));
        edits.extend(window.wheel(-0.2));
        edits.extend(window.frame(vec![Event::PointerMoved(place.center())]));
        edits.extend(window.wheel(0.2));
        let away = place.center() - vec2(0.0, 24.0);
        edits.extend(window.frame(vec![Event::PointerMoved(away)]));
    }
    assert_eq!(edits, []);
}

#[test]
fn dragging_a_name_is_one_edit_when_people_let_go() {
    let mut window = Window::new();
    let from = window.find("speed").unwrap();
    let mut edits = window.frame(vec![Event::PointerMoved(from)]);
    edits.extend(window.frame(vec![window.button(from, true)]));
    for x in [8.0, 16.0, 12.0] {
        edits.extend(window.frame(vec![Event::PointerMoved(from + vec2(x, 0.0))]));
    }
    // Waiting doesn't write it.
    edits.extend(window.wait(10));
    assert!(
        edits
            .iter()
            .all(|edit| matches!(edit.change, Change::Try(_)))
    );
    let to = from + vec2(12.0, 0.0);
    edits.extend(window.frame(vec![window.button(to, false)]));
    assert_eq!(tried(edits), done(&["3", "4", "3.5"], "3.5"));
}

#[test]
fn tab_goes_through_all_rows_and_brings_them_into_view() {
    let mut window = Window::new();
    window.height = 100.0;
    window.focus("speed", 0);
    let mut stops = Vec::new();
    for _ in 0..20 {
        window.press(Key::Tab);
        window.wait(3);
        stops.push(window.focused());
        let place = window
            .focused()
            .and_then(|id| window.context.read_response(id));
        if let Some(place) = place.map(|control| control.rect) {
            assert!(place.top() >= -1.0 && place.bottom() <= 101.0, "{place}");
        }
    }
    let at = |name, part| {
        let is_it = |stop: &Option<Id>| *stop == Some(Window::id(name, part));
        stops.iter().position(is_it)
    };
    assert_eq!([0, 1, 2].map(|part| at("move", part)), [0, 1, 2].map(Some));
    // After a list, a tick, two lists and the button with the color.
    assert_eq!([0, 1, 2].map(|part| at("tint", part)), [8, 9, 10].map(Some));
    assert_eq!(at("note", 0), Some(11));

    // Around again to the last one.
    let mut tries = 0..20;
    while window.focused() != Some(Window::id("note", 0)) {
        tries.next().expect("Tab doesn't come around");
        window.press(Key::Tab);
        window.wait(3);
    }
    window.hold(SHIFT);
    for expected in [("tint", 2), ("tint", 1), ("tint", 0)] {
        window.press(Key::Tab);
        window.wait(2);
        let (name, part) = expected;
        assert_eq!(window.focused(), Some(Window::id(name, part)));
    }
    assert!(window.scrolled > 5.0);
}

#[test]
fn a_click_selects_the_text_and_tab_writes_it() {
    let mut window = Window::new();
    window.focus("speed", 0);
    assert_eq!(window.write("4"), []);
    assert_eq!(window.wait(20), [], "it writes before people are done");
    let mut edits = window.press(Key::Tab);
    edits.extend(window.wait(3));
    assert_eq!(edits, wrote("speed", "4"));
    // Three numbers are one edit.
    for text in ["1", "2", "3"] {
        assert_eq!(window.write(text), []);
        edits = window.press(Key::Tab);
    }
    edits.extend(window.wait(3));
    assert_eq!(edits, wrote("move", "1 2 3"));
    // With Shift too.
    window.focus("note", 0);
    window.write("hello there");
    window.hold(SHIFT);
    let mut edits = window.press(Key::Tab);
    edits.extend(window.wait(3));
    assert_eq!(edits, wrote("note", "hello there"));
}

#[test]
fn enter_writes_and_keeps_the_focus() {
    let mut window = Window::new();
    window.focus("speed", 0);
    window.write("4");
    assert_eq!(window.press(Key::Enter), wrote("speed", "4"));
    window.write("5");
    assert_eq!(window.press(Key::Enter), wrote("speed", "5"));
    assert_eq!(window.press(Key::Enter), []);
    assert_eq!(window.focused(), Some(Window::id("speed", 0)));
    // Beyond the limit, and nothing at all.
    window.write("99");
    assert_eq!(window.press(Key::Enter), wrote("speed", "10"));
    window.press(Key::Backspace);
    assert_eq!(window.press(Key::Enter), [edit("speed", Change::Reset)]);
    assert_eq!(window.wait(3), []);
    assert_eq!(window.shown("speed", 0), "2");
}

#[test]
fn escape_takes_back_what_was_typed_or_turned() {
    let mut window = Window::new();
    window.focus("speed", 0);
    window.write("4");
    let mut edits = window.press(Key::Escape);
    edits.extend(window.wait(10));
    assert_eq!(edits, []);
    assert_eq!(window.shown("speed", 0), "2");

    window.focus("speed", 0);
    let mut edits = window.press(Key::ArrowUp);
    edits.extend(window.press(Key::Escape));
    edits.extend(window.wait(10));
    let texts = vec!["2.5".to_owned()];
    assert_eq!(tried(edits), (texts, Some(Change::TakeBack)));
    assert_eq!(window.shown("speed", 0), "2");
}

#[test]
fn finish_returns_what_is_not_written_yet() {
    let mut window = Window::new();
    window.focus("note", 0);
    window.write("half a sen");
    assert!(window.table.is_writing());
    assert_eq!(window.table.finish(), wrote("note", "half a sen"));
    assert!(!window.table.is_writing());
    assert_eq!(window.table.finish(), []);
    window.wait(3);
    window.focus("speed", 0);
    window.press(Key::ArrowUp);
    assert_eq!(window.table.finish(), wrote("speed", "2.5"));
    assert_eq!(window.wait(10), []);
}

#[test]
fn leaving_the_rows_keeps_only_what_can_not_be_written() {
    let mut window = Window::new();
    window.focus("note", 0);
    window.write("bad");
    let unwritten: Vec<_> = window.table.unwritten().collect();
    assert_eq!(unwritten, [("note", "bad")]);
    assert_eq!(window.table.leave(), wrote("note", "bad"));
    assert_eq!(window.table.unwritten().count(), 0);
    window.table.refused("note", "Not like this.".into());
    window.wait(3);
    assert_eq!(window.shown("note", 0), "bad");
    assert!(window.find("Not like this.").is_some());
    // What was taken is forgotten, and the map counts.
    window.focus("speed", 0);
    window.write("4");
    assert_eq!(window.table.leave(), wrote("speed", "4"));
    assert_eq!(window.wait(3), []);
    assert_eq!(window.shown("speed", 0), "2");
    window.write(" fast");
    assert_eq!(window.table.leave(), []);
    window.wait(3);
    assert_eq!(window.shown("speed", 0), "2 fast");
}

#[test]
fn without_a_value_a_row_says_what_happens() {
    let mut window = Window::new();
    window.automatic = BTreeMap::from([("speed", "as fast as it can"), ("tint", "from the sky")]);
    window.wait(2);
    assert_eq!(window.shown("speed", 0), "as fast as it can");
    // The default is only where people begin.
    window.focus("speed", 0);
    let (_, last) = tried([window.press(Key::ArrowUp), window.wait(6)].concat());
    assert_eq!(last, Some(Change::Write("2.5".into())));
    assert_eq!(
        window.click_on("from the sky"),
        wrote("tint", "255 255 255")
    );
    window.wait(2);
    assert!(window.find("from the sky").is_none());
    assert_eq!(window.shown("tint", 0), "255");
}

#[test]
fn a_change_of_the_map_leaves_what_someone_types() {
    let mut window = Window::new();
    window.focus("note", 0);
    window.write("mine");
    window.map.insert("note".into(), "theirs".into());
    window.map.insert("speed".into(), "7".into());
    // Other rows come and go above it.
    window.properties.remove(1);
    assert_eq!(window.wait(5), []);
    assert_eq!(window.focused(), Some(Window::id("note", 0)));
    assert_eq!(window.shown("speed", 0), "7");
    window.write(" text");
    assert_eq!(window.press(Key::Enter), wrote("note", "mine text"));
}

#[test]
fn what_was_written_stays_until_the_map_says_it() {
    let mut window = Window::new();
    window.is_slow = true;
    window.focus("speed", 0);
    window.write("4");
    assert_eq!(window.press(Key::Enter), wrote("speed", "4"));
    window.wait(5);
    assert_eq!(window.shown("speed", 0), "4");
    // Back to what the map still says is a change too.
    window.write("2");
    assert_eq!(window.press(Key::Enter), wrote("speed", "2"));
    // Something else came first.
    window.map.insert("speed".into(), "9".into());
    window.wait(2);
    assert_eq!(window.shown("speed", 0), "9");
}

#[test]
fn a_refused_text_stays_with_the_reason() {
    let mut window = Window::new();
    window.is_slow = true;
    window.focus("note", 0);
    window.write("bad");
    assert_eq!(window.press(Key::Enter), wrote("note", "bad"));
    window.table.refused("note", "Not like this.".into());
    window.wait(20);
    assert!(window.find("Not like this.").is_some());
    assert_eq!(window.shown("note", 0), "bad");
    // Enter tries it again, and Escape gives up.
    assert_eq!(window.press(Key::Enter), wrote("note", "bad"));
    window.table.refused("note", "Not like this.".into());
    window.press(Key::Escape);
    assert_eq!(window.wait(2), []);
    assert!(window.find("Not like this.").is_none());
    assert_eq!(window.shown("note", 0), "");
}

#[test]
fn something_that_is_no_number_is_not_written() {
    let mut window = Window::new();
    window.focus("speed", 0);
    window.write("fast");
    assert_eq!(window.press(Key::Enter), []);
    window.frame(Vec::new());
    assert_eq!(window.shown("speed", 0), "fast");
    let problem = |window: &Window| {
        let mut texts = window.texts.iter();
        texts.any(|(text, _)| text.contains("fast") && text.len() > 10)
    };
    assert!(problem(&window), "{:?}", window.texts);
    window.press(Key::ArrowUp);
    assert_eq!(window.shown("speed", 0), "fast");
    window.write("3");
    assert_eq!(window.press(Key::Enter), wrote("speed", "3"));
    window.frame(Vec::new());
    assert!(!problem(&window));
}

#[test]
fn values_that_do_not_agree_are_empty_until_people_write() {
    let mut window = Window::new();
    window.mixed = vec!["speed", "move"];
    window.is_slow = true;
    window.map.insert("speed".into(), "4".into());
    window.wait(2);
    assert_eq!(window.shown("speed", 0), "several");
    // Going through changes nothing.
    window.focus("speed", 0);
    let mut edits = window.press(Key::Tab);
    edits.extend(window.wait(2));
    assert_eq!(edits, []);
    // The others keep what they have.
    window.write("1");
    let mut edits = window.press(Key::Tab);
    edits.extend(window.wait(2));
    edits.extend(window.click(window.place("note", 0).center()));
    edits.extend(window.wait(2));
    assert_eq!(edits, wrote("move", "1 _ _"));
    window.map.insert("move".into(), "_ _ 3".into());
    window.wait(20);
    assert_eq!([0, 2].map(|i| window.shown("move", i)), ["...", "3"]);
    window.map.remove("move");
    // If they agree, all three are needed.
    window.mixed.pop();
    window.wait(20);
    window.focus("move", 0);
    window.write(" ");
    window.press(Key::Tab);
    window.focus("note", 0);
    assert_eq!(window.wait(2), []);
    assert!(window.find("Write all three numbers.").is_some());
    // The same as the first of them is still a change for the others.
    window.focus("speed", 0);
    window.write("4");
    assert_eq!(window.press(Key::Enter), wrote("speed", "4"));
}

#[test]
fn a_choice_is_written_at_once_and_keeps_the_focus() {
    let mut window = Window::new();
    window.click_on("Nobody can use it");
    window.wait(2);
    assert_eq!(window.click_on("hold"), wrote("use", "hold"));
    let button = window.focused().unwrap();
    window.wait(2);
    assert_eq!(window.focused(), Some(button));
    assert!(
        window.find("Nobody can use it").is_none(),
        "the list is open"
    );
    // A value that is none of the choices can be seen.
    window.map.insert("use".into(), "kick".into());
    window.wait(2);
    assert!(window.find("kick").is_some());
}

#[test]
fn ticks_links_and_names_are_written_at_once() {
    let mut window = Window::new();
    assert_eq!(window.click(window.control("open")), wrote("open", "true"));
    assert_eq!(window.click(window.control("open")), wrote("open", "false"));

    window.map.insert("target".into(), "gone bell".into());
    window.wait(2);
    window.click_on("gone bell");
    window.wait(2);
    // There are many, so people can write at once to find one.
    window.write("GA");
    window.wait(1);
    assert!(window.find("bell").is_none());
    assert_eq!(window.click_on("gate"), wrote("target", "gone bell gate"));
    window.press(Key::Escape);
    window.wait(2);
    window.click_on("gone bell gate");
    window.wait(2);
    assert_eq!(window.click_on("gone"), wrote("target", "bell gate"));
    window.press(Key::Escape);
    window.wait(2);

    window.click(window.control("follow"));
    window.wait(2);
    assert_eq!(window.click_on("hall"), wrote("follow", "hall"));
    window.wait(2);
    assert!(window.find("bell").is_none(), "the list is open");
}

#[test]
fn only_what_the_map_says_can_go_back_to_the_default() {
    let mut window = Window::new();
    let icon = Icon::Undo.letter().to_string();
    assert_eq!(window.find(&icon), None);
    window.map.insert("speed".into(), "4".into());
    window.wait(2);
    assert_eq!(window.click_on(&icon), [edit("speed", Change::Reset)]);
    window.wait(2);
    assert_eq!(window.find(&icon), None);
    assert_eq!(window.shown("speed", 0), "2");
}

#[test]
fn closing_a_group_writes_what_is_in_it() {
    let mut window = Window::new();
    window.focus("speed", 0);
    window.write("4");
    let mut edits = window.click_on("First");
    edits.extend(window.wait(3));
    assert_eq!(edits, wrote("speed", "4"));
    assert!(window.find("speed").is_none() && window.find("note").is_some());
    window.click_on("First");
    window.wait(2);
    assert_eq!(window.shown("speed", 0), "4");
}

#[test]
fn a_letter_right_before_tab_is_not_lost() {
    let mut window = Window::new();
    window.focus("note", 0);
    let tab = Event::Key {
        key: Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut edits = window.frame(vec![Event::Text("a".into()), tab]);
    edits.extend(window.wait(3));
    assert_eq!(edits, wrote("note", "a"));
}
