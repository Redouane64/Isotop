// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What every scripting language has to do. The tests of its module write the
//! [`Scripts`] in that language and give them to [`check`].

use glam::Vec3;
use modules::{Module, assemble};
use script_api::{
    Error, Function, Functions, Kind, Languages, Limits, MAX_LIST, MAX_SOURCE_BYTES, Parameter,
    Problem, Script, Value,
};
use std::time::{Duration, Instant};
use world::{EntityId, EntityType, EntityTypes, PlayerId, World};

/// The same scripts in one language. Unless something else is said, a script
/// defines the function `run`.
///
/// They can call these functions of the engine: `echo(value?) -> value?` for
/// text, `echo_number`, `echo_bool`, `echo_vector`, `echo_entity`, `echo_player` and
/// `echo_list` for other kinds, `swap(a, b) -> b, a` for a text and a number, and `refuse()`, which
/// always fails.
pub struct Scripts {
    pub file_ending: &'static str,
    /// Seven functions, named `run_text`, `run_number`, `run_bool`, `run_vector`,
    /// `run_entity`, `run_player` and `run_list`. Each gives its input to the `echo` of that kind and
    /// returns the result. `run_nothing` calls `echo` without an input.
    pub echo: &'static str,
    /// Returns the two results of `swap` with its own two inputs.
    pub swap: &'static str,
    /// Gets a list of two values and returns a new list, with them the other way
    /// round.
    pub turn: &'static str,
    /// Returns its input four times.
    pub repeat: &'static str,
    /// Calls `echo("loading")` while it is loaded, and defines nothing.
    pub call_while_loading: &'static str,
    /// Remembers the text `a`. Each `run` adds another `a` and returns the text.
    pub remember: &'static str,
    /// Can't be read, because of a mistake in the line given.
    pub broken: Mistake,
    /// Fails by itself, with a message that contains `out of luck`.
    pub fail: Mistake,
    /// Calls `echo` with a number.
    pub wrong_kind: Mistake,
    /// Calls `echo` with two texts.
    pub too_many: Mistake,
    /// Calls `missing`, which nobody defines.
    pub unknown: Mistake,
    /// Calls `refuse`.
    pub refused: Mistake,
    /// Never comes to an end.
    pub endless: &'static str,
    /// Defines nothing, because loading it never comes to an end.
    pub endless_loading: &'static str,
    /// Calls itself without an end.
    pub recursion: &'static str,
    /// Remembers more and more.
    pub hoard: &'static str,
}

/// A script with a mistake that an error has to find.
pub struct Mistake {
    pub source: &'static str,
    /// Where the mistake is, from 1. Better not the first or the last line.
    pub line: usize,
}

const LIMITS: Limits = Limits {
    time: Duration::from_secs(5),
    memory: 8 << 20,
};
const SHORT: Limits = Limits {
    time: Duration::from_millis(50),
    ..LIMITS
};
/// A script that is stopped much later than its limit counts as not stopped.
/// Generous, because the computer may be busy.
const MUCH_LATER: Duration = Duration::from_secs(4);

/// Panics if a language does something wrong.
pub fn check(module: &dyn Module, scripts: &Scripts) {
    let languages = assemble(&[module]).unwrap().take().unwrap();
    let bench = Bench {
        languages,
        functions: functions(),
        scripts,
    };
    let checks: &[(&str, Check)] = &[
        ("values arrive unchanged", values),
        ("functions can have several inputs and results", several),
        ("lists can be read and made", lists),
        ("the engine can be called while loading", while_loading),
        ("scripts remember, each on its own", remembering),
        ("mistakes are found in their line", mistakes),
        ("unknown functions are reported", unknown_functions),
        ("unknown calls are found without running", calls),
        ("a stopped script stays stopped", stopping),
        ("the time limit holds", time_limit),
        ("endless recursion does no harm", recursion),
        ("the memory limit holds", memory_limit),
        ("copies count as memory", copies),
        ("scripts that are too long are refused", length_limit),
    ];
    for (name, check) in checks {
        // Shown when a test fails.
        println!("{}: {name}", scripts.file_ending);
        check(&bench);
    }
}

type Check = fn(&Bench);

struct Bench<'a> {
    languages: Languages,
    functions: Functions<Calls>,
    scripts: &'a Scripts,
}

/// The inputs that `echo` got.
type Calls = Vec<Value>;

impl Bench<'_> {
    fn load(&self, source: &str, limits: Limits, calls: &mut Calls) -> Result<Script, Error> {
        let mut engine = self.functions.on(calls);
        self.languages
            .load(&self.file(), source, limits, &mut engine)
    }

    fn start(&self, source: &str) -> Script {
        let script = self.load(source, LIMITS, &mut Calls::new());
        script.unwrap_or_else(|error| panic!("{error}"))
    }

    fn call(&self, script: &mut Script, name: &str, inputs: &[Value]) -> Result<Vec<Value>, Error> {
        script.call(name, inputs, &mut self.functions.on(&mut Calls::new()))
    }

    fn file(&self) -> String {
        format!("scripts/test.{}", self.scripts.file_ending)
    }
}

fn functions() -> Functions<Calls> {
    let mut functions = Functions::default();
    let echoes = [
        ("echo", Kind::Text),
        ("echo_number", Kind::Number),
        ("echo_bool", Kind::Bool),
        ("echo_vector", Kind::Vector),
        ("echo_entity", Kind::Entity),
        ("echo_player", Kind::Player),
        ("echo_list", Kind::List(&Kind::Any)),
    ];
    for (name, kind) in echoes {
        let value = Parameter::new("value", kind, "Anything of this kind").optional();
        let echo = Function {
            name,
            description: "Returns its input",
            inputs: vec![value.clone()],
            results: vec![value],
        };
        let logic = |calls: &mut Calls, inputs: &[Value]| {
            calls.extend_from_slice(inputs);
            Ok(inputs.to_vec())
        };
        functions.register(echo, logic).unwrap();
    }

    let text = Parameter::new("text", Kind::Text, "Any text");
    let number = Parameter::new("number", Kind::Number, "Any number");
    let swap = Function {
        name: "swap",
        description: "Returns its inputs the other way round",
        inputs: vec![text.clone(), number.clone()],
        results: vec![number, text],
    };
    let logic = |_: &mut Calls, inputs: &[Value]| Ok(vec![inputs[1].clone(), inputs[0].clone()]);
    functions.register(swap, logic).unwrap();

    let refuse = Function {
        name: "refuse",
        description: "Always fails",
        inputs: Vec::new(),
        results: Vec::new(),
    };
    let logic = |_: &mut Calls, _: &[Value]| Err("not today".into());
    functions.register(refuse, logic).unwrap();
    functions
}

fn entities() -> [EntityId; 2] {
    let mut types = EntityTypes::default();
    types
        .register(EntityType::new("thing", "Anything"))
        .unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    // The second reuses the place of the first, so the whole id has to survive.
    let first = world.create("thing").unwrap();
    world.remove(first).unwrap();
    [first, world.create("thing").unwrap()]
}

/// The first has the same number as an entity.
fn players() -> [PlayerId; 2] {
    let [first, _] = entities();
    [first.to_bits(), u64::from(u32::MAX)].map(PlayerId::from_bits)
}

fn every_list() -> [Vec<Value>; 4] {
    let [entity, _] = entities();
    let [player, _] = players();
    let number = |i| Value::Number(i as f64);
    [
        vec![],
        (0..MAX_LIST).map(number).collect(),
        vec![Value::Entity(entity), Value::Player(player)],
        vec![
            Value::Bool(false),
            Value::Text("a b".into()),
            Value::Vector(Vec3::X),
        ],
    ]
}

fn values(bench: &Bench) {
    let mut script = bench.start(bench.scripts.echo);
    let long = "long ".repeat(10_000);
    let texts = [
        "",
        "two words",
        "Grüße, 世界 🎮",
        "\"'\\\n\r\t\0]]--${x}%s",
        &long,
    ];
    let numbers = [0.0, -1.5, 0.1, 9_007_199_254_740_991.0, f64::MAX, 5e-324];
    let texts = texts.map(|text| ("run_text", Value::Text(text.into())));
    let numbers = numbers.map(|number| ("run_number", Value::Number(number)));
    let vectors = [Vec3::new(1.0, -2.5, 0.1), Vec3::splat(f32::MAX)]
        .map(|vector| ("run_vector", Value::Vector(vector)));
    let entities = entities().map(|id| ("run_entity", Value::Entity(id)));
    let players = players().map(|id| ("run_player", Value::Player(id)));
    let lists = every_list().map(|values| ("run_list", Value::List(values)));
    let ids = entities.into_iter().chain(players);
    let others = [
        ("run_bool", Value::Bool(true)),
        ("run_bool", Value::Bool(false)),
        ("run_text", Value::Nothing),
    ];
    let all = texts.into_iter().chain(numbers).chain(vectors);
    for (function, value) in all.chain(ids).chain(lists).chain(others) {
        let mut calls = Calls::new();
        let mut engine = bench.functions.on(&mut calls);
        let results = script.call(function, std::slice::from_ref(&value), &mut engine);
        drop(engine);
        assert_eq!(results.unwrap(), std::slice::from_ref(&value));
        assert_eq!(calls, [value]);
    }

    let results = bench.call(&mut script, "run_nothing", &[]).unwrap();
    assert_eq!(results, [Value::Nothing]);
    for bad in [f64::INFINITY, f64::NAN] {
        let error = bench.call(&mut script, "run_number", &[Value::Number(bad)]);
        let error = error.expect_err("not a finite number, so the engine refuses it");
        assert_failed(&error, "finite");
    }
}

fn several(bench: &Bench) {
    let mut script = bench.start(bench.scripts.swap);
    let [text, number] = [Value::Text("a".into()), Value::Number(2.0)];
    let results = bench.call(&mut script, "run", &[text.clone(), number.clone()]);
    assert_eq!(results.unwrap(), [number, text]);
}

fn lists(bench: &Bench) {
    let mut script = bench.start(bench.scripts.turn);
    let [first, second] = players().map(Value::Player);
    let list = Value::List(vec![first.clone(), second.clone()]);
    let results = bench.call(&mut script, "run", &[list]);
    assert_eq!(results.unwrap(), [Value::List(vec![second, first])]);

    // An entity is no player and no list, and the other way round.
    let mut script = bench.start(bench.scripts.echo);
    let entity = Value::Entity(entities()[0]);
    let player = Value::Player(players()[0]);
    for (function, value, expected) in [
        ("run_player", &entity, "must be: player, not: entity"),
        ("run_entity", &player, "must be: entity, not: player"),
        ("run_list", &entity, "must be: list, not: entity"),
    ] {
        let error = bench.call(&mut script, function, std::slice::from_ref(value));
        assert_failed(&error.unwrap_err(), expected);
    }
    // The texts in a list are copies too.
    let long = "a".repeat(LIMITS.memory / 5);
    let list = Value::List(vec![Value::Text(long); 3]);
    let mut script = bench.start(bench.scripts.repeat);
    let error = bench.call(&mut script, "run", &[list]).unwrap_err();
    assert_eq!(error.problem, Problem::MemoryLimit);
}

fn while_loading(bench: &Bench) {
    let mut calls = Calls::new();
    let source = bench.scripts.call_while_loading;
    bench.load(source, LIMITS, &mut calls).unwrap();
    assert_eq!(calls, [Value::Text("loading".into())]);
}

fn remembering(bench: &Bench) {
    let mut scripts = [(); 2].map(|()| bench.start(bench.scripts.remember));
    for expected in ["aa", "aaa"] {
        for script in &mut scripts {
            let results = bench.call(script, "run", &[]).unwrap();
            assert_eq!(results, [Value::Text(expected.into())]);
        }
    }
}

fn mistakes(bench: &Bench) {
    let broken = &bench.scripts.broken;
    let error = bench.load(broken.source, LIMITS, &mut Calls::new());
    let error = error.err().expect("this script can't be read");
    assert_eq!(
        (&error.file, error.line),
        (&bench.file(), Some(broken.line))
    );
    assert_failed(&error, "");

    let Scripts {
        fail,
        wrong_kind,
        too_many,
        unknown,
        refused,
        ..
    } = bench.scripts;
    let cases = [
        (fail, "out of luck"),
        (wrong_kind, "`value` must be: text"),
        (too_many, "takes 1 inputs, not 2"),
        // Not every language says what is missing.
        (unknown, ""),
        (refused, "not today"),
    ];
    for (mistake, message) in cases {
        let mut script = bench.start(mistake.source);
        // The second time shows that a mistake doesn't stop the script.
        for _ in 0..2 {
            let error = bench.call(&mut script, "run", &[]).unwrap_err();
            assert_eq!(
                (&error.file, error.line),
                (&bench.file(), Some(mistake.line))
            );
            assert_failed(&error, message);
        }
    }
}

fn assert_failed(error: &Error, expected: &str) {
    match &error.problem {
        Problem::Failed(message) => assert!(message.contains(expected), "{error}"),
        _ => panic!("{error}"),
    }
}

fn unknown_functions(bench: &Bench) {
    let mut script = bench.start(bench.scripts.swap);
    // The engine's own functions are not the script's.
    for name in ["jump", "echo", ""] {
        let error = bench.call(&mut script, name, &[]).unwrap_err();
        assert_eq!(error.problem, Problem::UnknownFunction(name.into()));
        assert!(!script.defines(name));
    }
    assert!(script.defines("run"));
}

/// A language that can't tell finds nothing.
fn calls(bench: &Bench) {
    let scripts = bench.scripts;
    let unknown = &scripts.unknown;
    let is_known = |name: &str| bench.functions.list().iter().any(|f| f.name == name);
    for source in [scripts.echo, scripts.swap, scripts.turn, unknown.source] {
        for call in bench.languages.calls(&bench.file(), source) {
            let is_unknown = call.function == "missing" && source == unknown.source;
            assert!(is_unknown && call.line == unknown.line || is_known(&call.function));
        }
    }
}

fn stopping(bench: &Bench) {
    let mut script = bench.start(bench.scripts.remember);
    script.stop();
    assert_stopped(bench, &mut script);
}

fn assert_stopped(bench: &Bench, script: &mut Script) {
    let error = bench.call(script, "run", &[]).unwrap_err();
    assert_eq!(error.problem, Problem::Stopped);
    // And no other script notices.
    values(bench);
}

fn time_limit(bench: &Bench) {
    let start = Instant::now();
    let source = bench.scripts.endless_loading;
    let error = bench.load(source, SHORT, &mut Calls::new());
    let error = error.err().expect("this script never ends");
    assert_eq!(error.problem, Problem::TimeLimit);
    assert!(start.elapsed() < MUCH_LATER);

    let source = bench.scripts.endless;
    // Loading may take longer than a call.
    let mut script = bench.start(source);
    script.set_time_limit(SHORT.time);
    // The limit is for each call, so waiting between them takes nothing from it.
    std::thread::sleep(SHORT.time);
    let start = Instant::now();
    let error = bench.call(&mut script, "run", &[]).unwrap_err();
    assert_eq!(error.problem, Problem::TimeLimit);
    assert!((SHORT.time..MUCH_LATER).contains(&start.elapsed()));
    assert_stopped(bench, &mut script);
}

fn recursion(bench: &Bench) {
    let mut script = bench.start(bench.scripts.recursion);
    // Languages may see this as a mistake or as too much of something.
    bench.call(&mut script, "run", &[]).unwrap_err();
    values(bench);
}

fn memory_limit(bench: &Bench) {
    let mut script = bench.start(bench.scripts.hoard);
    let error = bench.call(&mut script, "run", &[]).unwrap_err();
    assert_eq!(error.problem, Problem::MemoryLimit);
    assert_stopped(bench, &mut script);
}

fn copies(bench: &Bench) {
    let mut script = bench.start(bench.scripts.repeat);
    let short = Value::Text("a".into());
    let results = bench.call(&mut script, "run", std::slice::from_ref(&short));
    assert_eq!(results.unwrap(), vec![short; 4]);
    // The script has room for this text, but the engine would get four of it.
    let long = Value::Text("a".repeat(LIMITS.memory / 3));
    let error = bench.call(&mut script, "run", &[long]).err();
    let error = error.expect("the four are more than the limit");
    assert_eq!(error.problem, Problem::MemoryLimit);
}

fn length_limit(bench: &Bench) {
    let mut source = bench.scripts.swap.to_string();
    source += &"\n".repeat(MAX_SOURCE_BYTES - source.len());
    bench.start(&source);
    source += "\n";
    let error = bench.load(&source, LIMITS, &mut Calls::new());
    let error = error.err().expect("this script is too long");
    assert_eq!(error.problem, Problem::TooLong);
}
