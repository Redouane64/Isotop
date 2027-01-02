// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Files come back as they were, and damaged ones are refused with the place.

use std::collections::{BTreeMap, BTreeSet};

use save_format::{
    Apart, Entity, Error, FORMAT, Form, Node, Notes, Part, State, Structure, encode, read_info,
    read_state,
};

/// Makes files in which no value equals its default, from what the structure says. So it
/// also has whatever is added to the structure later.
struct Maker {
    structure: Structure,
    /// How many of each kind there are already. They take turns.
    made: BTreeMap<String, usize>,
    /// The choices and words that were written, each with its part.
    written: BTreeSet<(String, &'static str)>,
}

impl Maker {
    fn new() -> Self {
        Self {
            structure: Structure::of_files(),
            made: BTreeMap::new(),
            written: BTreeSet::new(),
        }
    }

    /// The next one of this kind, out of so many.
    fn turn(&mut self, kind: &str, count: usize) -> usize {
        let made = self.made.entry(kind.into()).or_default();
        *made += 1;
        (*made - 1) % count
    }

    /// Another value than the default.
    fn make(&mut self, kind: &str, default: Option<&str>) -> Node<'static> {
        if let Some(kind) = kind.strip_suffix(", left out if damaged") {
            return self.make(kind, default);
        }
        if let Some(kind) = kind.strip_suffix(", or null") {
            return self.make(kind, None);
        }
        if let Some(kind) = kind.strip_suffix(" by name") {
            let names = ["a", "b"].into_iter();
            return Node::Map(names.map(|n| (n.into(), self.make(kind, None))).collect());
        }
        if let Some(kind) = kind.strip_prefix("list of ") {
            return Node::List((0..4).map(|_| self.make(kind, None)).collect());
        }
        if kind.starts_with("value (") {
            return match self.turn(kind, 6) {
                0 => Node::Bool(false),
                1 => self.make("precise number", None),
                2 => Node::Text("".into()),
                3 => self.make("3 x number", None),
                4 => Node::Map(vec![("entity".into(), Node::Nothing)]),
                _ => Node::Map(vec![("entity".into(), Node::Whole(3))]),
            };
        }
        if let Some((count, kind)) = kind.split_once(" x ") {
            let count = count.parse().unwrap();
            return Node::List((0..count).map(|_| self.make(kind, None)).collect());
        }
        if let Some(largest) = kind.strip_prefix("whole number up to ") {
            return Node::Whole(largest.parse().unwrap());
        }
        match kind {
            "yes or no" => Node::Bool(default != Some("true")),
            "whole number from -128 to 127" => Node::Negative(127),
            "number" => {
                let numbers = [f32::INFINITY, -0.0, f32::NAN, 0.1, f32::NEG_INFINITY, 1e-45];
                Node::Float(numbers[self.turn(kind, numbers.len())].into())
            }
            "precise number" => {
                let numbers = [f64::INFINITY, 0.1, -0.0, f64::NAN, f64::MIN_POSITIVE];
                Node::Float(numbers[self.turn(kind, numbers.len())])
            }
            "text" => Node::Text("Tür \"1\"".into()),
            "bytes" => Node::Bytes(vec![0, 255, 7].into()),
            "entity" => Node::Whole(70_000),
            "player or \"left\"" => match self.turn(kind, 2) {
                0 => Node::Whole(0),
                _ => Node::Text("left".into()),
            },
            _ => self.make_part(kind, default),
        }
    }

    fn make_part(&mut self, name: &str, default: Option<&str>) -> Node<'static> {
        let mut parts = self.structure.parts.iter();
        let part = parts.find(|part| part.name == name);
        let part = part.unwrap_or_else(|| panic!("teach Maker the kind {name}"));
        let form = part.form;
        let fields = part.fields.iter();
        let fields = fields.map(|f| (f.name, f.kind.clone(), f.default.clone()));
        let mut fields: Vec<_> = fields.collect();
        if form != Form::Record {
            let turn = self.turn(name, fields.len());
            fields = vec![fields.swap_remove(turn)];
        }
        if form == Form::Choice {
            self.written.insert((name.into(), fields[0].0));
        }
        if form == Form::Word {
            let word = fields[0].0;
            return match default == Some(&format!("{word:?}")) {
                true => self.make_part(name, default),
                false => {
                    self.written.insert((name.into(), word));
                    Node::Text(word.into())
                }
            };
        }
        let values = fields.into_iter().map(|(name, kind, default)| {
            let value = self.make(&kind, default.as_deref());
            assert_ne!(Some(value.to_string()), default, "{name}");
            (name.into(), value)
        });
        Node::Map(values.collect())
    }
}

fn full_state() -> Node<'static> {
    Maker::new().make("State", None)
}

/// Writes a part of this node, and reads it again.
fn check<T: Part>(node: &Node, read: fn(&[u8], u32) -> Result<T, Error>) {
    let part = T::read(node.clone(), &mut Notes::default()).unwrap();
    let bytes = encode(&part).unwrap();
    // As texts, because a number that is none doesn't equal itself.
    let written = Node::parse(&bytes).unwrap().to_string();
    assert!(written == node.to_string(), "{written}\n\n{node}");
    assert!(read(&bytes, FORMAT).unwrap().is_same(&part));
}

#[test]
fn everything_comes_back() {
    let mut maker = Maker::new();
    for _ in 0..3 {
        check(&maker.make("State", None), read_state);
        check(&maker.make("Info", None), read_info);
    }
    for part in &maker.structure.parts {
        for field in part.fields.iter().filter(|_| part.form != Form::Record) {
            let choice = (part.name.into(), field.name);
            assert!(maker.written.contains(&choice), "not tested: {choice:?}");
        }
    }
    let text = full_state().to_string();
    for number in ["inf", "-inf", "-0.0", "NaN", "0.1"] {
        assert!(text.contains(number), "{number}");
    }
}

#[test]
fn numbers_are_compared_exactly() {
    for (a, b, is_same) in [
        (0.0, -0.0, false),
        (f32::NAN, f32::NAN, true),
        (1.0, 1.0 + f32::EPSILON, false),
        (f32::INFINITY, f32::INFINITY, true),
        (f32::INFINITY, f32::NEG_INFINITY, false),
    ] {
        assert_eq!(Some(vec![a]).is_same(&Some(vec![b])), is_same, "{a} {b}");
        let (a, b) = (f64::from(a), f64::from(b));
        assert_eq!([a].is_same(&[b]), is_same, "{a} {b}");
    }
}

#[test]
fn defaults_take_no_room() {
    let world = map([("ticks", Node::Whole(0))]);
    let state = read_node(map([("map", map([])), ("world", world)])).unwrap();
    assert_eq!(state.map.entities, []);
    assert_eq!(state.bodies, Apart(Vec::new()));
    let bytes = b"\xa2\x63map\xa0\x65world\xa1\x65ticks\x00";
    assert_eq!(encode(&state).unwrap(), bytes);
    let entity = map([("kind", Node::Whole(0))]);
    let entity = Entity::read(entity, &mut Notes::default()).unwrap();
    assert_eq!(encode(&entity).unwrap(), b"\xa1\x64kind\x00");
}

fn map<const N: usize>(values: [(&'static str, Node<'static>); N]) -> Node<'static> {
    Node::Map(values.map(|(name, value)| (name.into(), value)).into())
}

fn read_node(node: Node) -> Result<State, Error> {
    State::read(node, &mut Notes::default())
}

/// What is at these names and positions.
fn at<'a, 'b>(node: &'a mut Node<'b>, place: &str) -> &'a mut Node<'b> {
    place
        .split('.')
        .fold(node, |node, name| match name.parse::<usize>() {
            Ok(position) => &mut node.items_mut()[position],
            Err(_) => node.get_mut(name).unwrap(),
        })
}

/// Adds a value without replacing one.
fn push(node: &mut Node<'static>, name: &'static str, value: Node<'static>) {
    let Node::Map(values) = node else {
        panic!("{node}");
    };
    values.push((name.into(), value));
}

#[test]
fn what_is_wrong_is_refused_with_its_place() {
    type Damage = fn(&mut Node<'static>);
    let cases: [(Damage, &str); 13] = [
        (
            |state| *at(state, "entities.3.shapes.motion") = Node::Bool(true),
            "entities.3.shapes.motion: it is of another kind",
        ),
        (
            |state| *at(state, "entities.3.shapes.motion") = map([]),
            "entities.3.shapes.motion: it has to be one thing",
        ),
        (
            |state| *at(state, "entities.3.shapes.motion") = map([("fly", map([]))]),
            "entities.3.shapes.motion.fly: nobody knows it",
        ),
        (
            |state| {
                let both = map([("still", map([])), ("still", map([]))]);
                *at(state, "entities.3.shapes.motion") = both;
            },
            "entities.3.shapes.motion: it has to be one thing",
        ),
        (
            |state| drop(at(state, "entities.2").take("kind")),
            "entities.2.kind: it is missing",
        ),
        (
            |state| push(at(state, "entities.2"), "kind", Node::Whole(1)),
            "entities.2.kind: it is there twice",
        ),
        (
            |state| *at(state, "entities.2.kind") = Node::Whole(1 << 32),
            "entities.2.kind: it is too large",
        ),
        (
            |state| *at(state, "entities.2.kind") = Node::Negative(0),
            "entities.2.kind: it is of another kind",
        ),
        (
            |state| *at(state, "players.1.walk.0") = Node::Whole(128),
            "players.1.walk.0: it is too large",
        ),
        (
            |state| *at(state, "players.1.walk.1") = Node::Negative(128),
            "players.1.walk.1: it is too large",
        ),
        (
            |state| *at(state, "players.1.position") = Node::List(vec![Node::Float(1.0); 4]),
            "players.1.position: it has another number of values",
        ),
        (
            |state| push(at(state, "players.1.item.values"), "a", Node::Float(1.0)),
            "players.1.item.values.a: it is there twice",
        ),
        (|state| *state = Node::Nothing, "it is of another kind"),
    ];
    let full = full_state();
    assert!(read_node(full.clone()).is_ok());
    for (damage, error) in cases {
        let mut state = full.clone();
        damage(&mut state);
        assert_eq!(read_node(state).unwrap_err().to_string(), error);
    }
}

#[test]
fn unknown_names_are_ignored_everywhere() {
    let full = full_state();
    let mut state = full.clone();
    push(&mut state, "weather", Node::Text("rain".into()));
    push(at(&mut state, "entities.1"), "smell", map([]));
    push(at(&mut state, "entities.1"), "smell", Node::Nothing);
    let read = read_node(state).unwrap();
    assert!(read.is_same(&read_node(full).unwrap()));
}

#[test]
fn a_damaged_part_that_nobody_needs_becomes_empty() {
    let full = full_state();
    let mut state = full.clone();
    *at(&mut state, "bodies.1.parts.2.turn") = Node::Whole(1);
    *at(&mut state, "world.lights") = Node::Bool(true);
    let read = read_node(state).unwrap();
    let mut expected = read_node(full).unwrap();
    assert!(!expected.bodies.0.is_empty() && !expected.world.lights.0.is_empty());
    expected.bodies.0.clear();
    expected.world.lights.0.clear();
    assert!(read.is_same(&expected));
}
