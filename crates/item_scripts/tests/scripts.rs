// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which keys count, what item scripts can't do, and what happens to those that try.

mod common;

use common::{LONG, keys, logged, scripts, step, value, with_errors};
use item_scripts::{Input, ItemScripts, ItemState, Outcome, Times};
use script_api::Value;
use std::time::{Duration, Instant};

/// Says which keys it sees.
const KEYS: &str = "function step(now)
    if held('fire') then tell('held') end
    if pressed('fire') then tell('pressed') end
    if pressed('light') then tell('light') end
end";
const GOOD: &str = "state('steps', 0) function step() set('steps', get('steps') + 1) end";
const TICK: Duration = Duration::from_millis(17);

fn names(outcome: &Outcome) -> Vec<&str> {
    outcome.messages.iter().map(|m| m.name.as_str()).collect()
}

/// What is wrong with a script whose step does this, after `outside`.
fn why(outside: &str, inside: &str) -> String {
    let source = format!("state('a', 1) {outside}\nfunction step(now) set('a', 2) {inside} end");
    let mut scripts = scripts(&[("item", &source)]);
    let mut state = scripts.start("item", 0, 0).unwrap();
    let log = logged(|| {
        let outcome = step(&mut scripts, "item", &mut state, &[]);
        assert_eq!(outcome, Outcome::default(), "{inside}");
    });
    assert_eq!(state.values[0], 1.0, "{inside}");
    log
}

#[test]
fn keys_count_only_with_free_hands_and_after_they_were_let_go() {
    let mut scripts = scripts(&[("item", KEYS)]);
    // The key was held before the player took the item.
    let mut state = scripts.start("item", 10, keys(&["fire"])).unwrap();
    let mut sees = |hands_free, actions: &[&str]| {
        let input = Input {
            tick: state.tick + 1,
            held: keys(actions),
            hands_free,
        };
        let outcome = scripts.step("item", &mut state, input);
        names(&outcome).join(" ")
    };
    assert_eq!(sees(true, &["fire"]), "held");
    assert_eq!(sees(true, &[]), "");
    assert_eq!(sees(true, &["fire"]), "held pressed");
    assert_eq!(sees(true, &["fire", "light"]), "held light");
    // They pick something up, and throw it with the key.
    assert_eq!(sees(false, &["light"]), "");
    assert_eq!(sees(false, &["fire", "light"]), "");
    assert_eq!(sees(true, &["fire", "light"]), "");
    assert_eq!(sees(true, &["fire"]), "");
    assert_eq!(sees(true, &["light"]), "light");
    assert_eq!(sees(true, &["fire"]), "held pressed");
    // A key that nothing blocked before still has to be let go.
    assert_eq!(sees(false, &["fire"]), "");
    assert_eq!(sees(true, &["fire"]), "");
    assert_eq!(sees(true, &[]), "");
    assert_eq!(sees(true, &["fire"]), "held pressed");
}

#[test]
fn a_client_uses_the_numbers_that_its_server_gives_to_the_actions() {
    let mut scripts = scripts(&[("item", KEYS)]);
    let mut state = scripts.start("item", 0, 0).unwrap();
    // Also of actions that only one of them has.
    scripts.set_actions(&["bark", "light", "fire"].map(String::from));
    let mut sees = |held| {
        let input = Input {
            tick: state.tick + 1,
            held,
            hands_free: true,
        };
        names(&scripts.step("item", &mut state, input)).join(" ")
    };
    assert_eq!(sees(0b001), "");
    assert_eq!(sees(0b010), "light");
    assert_eq!(sees(0b110), "held pressed");
}

#[test]
fn now_counts_from_the_first_command_also_past_the_last_tick() {
    let mut scripts = scripts(&[("item", "function step(now) tell('now', now) end")]);
    let start = u32::MAX - 1;
    let mut state = scripts.start("item", start, 0).unwrap();
    let mut now = |after: u32| {
        let input = Input {
            tick: start.wrapping_add(after),
            held: 0,
            hands_free: true,
        };
        let outcome = scripts.step("item", &mut state, input);
        match outcome.messages[0].values[..] {
            [Value::Number(now)] => now,
            ref other => panic!("{other:?}"),
        }
    };
    assert_eq!([0, 1, 2, 3].map(&mut now), [0.0, 1.0, 2.0, 3.0]);
    // Three commands in the third tick after a pause, and one from the past.
    assert_eq!([6, 6, 6, 6, 2].map(&mut now), [4.0, 5.0, 6.0, 6.0, 6.0]);
}

#[test]
fn now_is_never_before_the_start() {
    let mut scripts = scripts(&[("item", "function step(now) tell('now', now) end")]);
    let mut state = scripts.start("item", 10, 0).unwrap();
    // A client that expects an earlier tick than the server had.
    let now = [8, 9, 10, 11].map(|tick| {
        let input = Input {
            tick,
            held: 0,
            hands_free: true,
        };
        let outcome = scripts.step("item", &mut state, input);
        outcome.messages[0].values.clone()
    });
    assert_eq!(now, [0.0, 0.0, 0.0, 1.0].map(|n| vec![Value::Number(n)]));
}

#[test]
fn an_item_without_a_script_does_nothing() {
    let mut scripts = scripts(&[("key", GOOD)]);
    assert_eq!(scripts.state_names("key"), ["steps"]);
    assert_eq!(scripts.start("crate", 0, 0), None);
    assert!(scripts.state_names("crate").is_empty());
    let mut state = ItemState::default();
    let outcome = step(&mut scripts, "crate", &mut state, &["fire"]);
    assert_eq!(outcome, Outcome::default());
    assert_eq!(state.tick, 1);
}

#[test]
fn scripts_that_cannot_work_are_left_out() {
    let nine = (0..9).map(|i| format!("state('s{i}', 0) "));
    let nine = nine.collect::<String>() + "function step() end";
    let (mut scripts, errors) = with_errors(
        &[
            ("a", "play_sound('early') function step() end"),
            ("b", "local a = 1"),
            ("c", "function step("),
            ("d", "entity_type('a', 'b') function step() end"),
            ("e", &nine),
            ("f", "state('x', 0) state('x', 0) function step() end"),
            ("g", "state('x', 1e300) function step() end"),
            ("h", "state('Not a name', 0) function step() end"),
            ("i", "state('x', 0/0) function step() end"),
            ("good", GOOD),
            ("good", GOOD),
        ],
        LONG,
    );
    let expected = [
        "a.luau:1: `play_sound`: this only works in a function that the engine calls",
        "b.luau: it needs a function `step`",
        "c.luau:1: ",
        "d.luau:1: attempt to call a nil value",
        "e.luau:1: `state`: a script can have 8 states",
        "f.luau:1: `state`: there already is a state `x`",
        "g.luau:1: `state`: `value` is too large",
        "h.luau:1: `state`: the name of the state needs small letters",
        "i.luau:1: `state`: `value` is not a finite number",
        "good.luau: `good` already has the script good.luau",
    ];
    assert_eq!(errors.len(), expected.len(), "{errors:?}");
    for (error, start) in errors.iter().zip(expected) {
        assert!(error.starts_with(start), "{error}");
    }
    assert_eq!(scripts.start("a", 0, 0), None);
    let mut state = scripts.start("good", 0, 0).unwrap();
    step(&mut scripts, "good", &mut state, &[]);
    assert_eq!(value(&scripts, "good", &state, "steps"), 1.0);
}

#[test]
fn a_call_with_a_mistake_changes_nothing() {
    for (code, wanted) in [
        (
            "tell('a') tilt(1, 1) kick(1, 1, 1) act('a') error('no')",
            "item.luau:2: no",
        ),
        (
            "held('jump')",
            "`jump` is no action of this project. There are: light, fire, reload, wave",
        ),
        ("pressed('')", "There are: light"),
        ("get('b')", "`b` is no state of this script. There are: a"),
        (
            "set('b', 1)",
            "`b` is no state of this script. There are: a",
        ),
        ("set('a', 1e39)", "`value` is too large"),
        ("set('a', -1e300)", "`value` is too large"),
        ("set('a', 0/0)", "`value` is not a finite number"),
        ("set('a', math.huge)", "`value` is not a finite number"),
        ("state('b', 1)", "this only works outside functions"),
        ("tilt(91, 0)", "`up` must be from -90 to 90"),
        ("kick(0, 1e300, 1)", "`left` must be from -90 to 90"),
        ("kick(0, 0, 3)", "`seconds` must be from 0 to 2"),
        ("play_sound('../a')", "the name of the sound"),
        ("play_sound('a', 0)", "`distance` must be from 0.1 to 1000"),
        ("for i = 1, 5 do play_sound('a') end", "can play 4 sounds"),
        ("for i = 1, 9 do tell('a') end", "can send 8 messages"),
        ("tell('a', ('b'):rep(65))", "can have 64 bytes"),
        ("tell('a', {1})", "a message takes numbers"),
        (
            "tell('a', 1, 2, 3, 4, 5, 6, 7, 8, 9)",
            "`tell` takes 9 inputs, not 10",
        ),
        ("tell('')", "the name of the message"),
        ("act('a b')", "the name of the action"),
        ("return 1/0", "not finite"),
        ("local s = ('a'):rep(1e8)", "too much memory"),
        (
            "local t = {} while true do table.insert(t, table.create(1000, 1)) end",
            "too much memory",
        ),
    ] {
        let log = why("", code);
        assert!(log.contains(wanted), "{code}: {log}");
        assert_eq!(log.matches("WARN").count(), 1, "{code}: {log}");
    }
}

#[test]
fn a_project_without_actions_says_so_and_more_than_sixteen_do_not_fit() {
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let mut log = |count: usize| {
        let actions: Vec<_> = (0..count).map(|i| format!("a{i}")).collect();
        let files = vec![("item.luau".into(), "function step() held('a16') end".into())];
        let (mut scripts, _) = ItemScripts::new(files, registry.slot(), &actions, LONG);
        let mut state = scripts.start("item", 0, 0).unwrap();
        logged(|| drop(step(&mut scripts, "item", &mut state, &[])))
    };
    assert!(log(0).contains("`a16` is no action of this project, which has none"));
    assert!(log(17).contains("There are: a0, a1"));
}

#[test]
fn messages_keep_their_values() {
    let code = "function step() tell('a', 1.5, nil, 'b', true, vector.one, nil) tell('b') end";
    let mut scripts = scripts(&[("item", code)]);
    let mut state = scripts.start("item", 0, 0).unwrap();
    let outcome = step(&mut scripts, "item", &mut state, &[]);
    let [
        Value::Number(1.5),
        Value::Nothing,
        Value::Text(text),
        Value::Bool(true),
        Value::Vector(_),
    ] = &outcome.messages[0].values[..]
    else {
        panic!("{outcome:?}");
    };
    assert_eq!(text, "b");
    assert!(outcome.messages[1].values.is_empty());
}

/// Reaches the limit of memory while someone holds the key `light`, on any computer.
const GREEDY: &str = "state('works', 0) function step()
    if held('light') then local s = ('a'):rep(1e8) end
    if pressed('fire') then set('works', get('works') + 1) end
    tell('works')
end";

#[test]
fn a_mistake_ends_only_its_own_call() {
    let code = "state('steps', 0) function step()
        set('steps', get('steps') + 1)
        if held('light') then error('no') end
        if held('fire') then for i = 1, 5 do play_sound('a') end end
        if held('wave') then return 0/0 end
        if pressed('reload') then tell('reload') end
    end";
    let mut scripts = scripts(&[("item", code)]);
    let [mut bad, mut good] = [(); 2].map(|()| scripts.start("item", 0, 0).unwrap());
    let log = logged(|| {
        for i in 0..300 {
            scripts.begin(TICK * i);
            let mistake = ["light", "fire", "wave"][i as usize % 3];
            let outcome = step(&mut scripts, "item", &mut bad, &[mistake, "reload"]);
            assert_eq!(outcome, Outcome::default());
            step(&mut scripts, "item", &mut good, &[]);
        }
    });
    // Someone else with the same item notices nothing.
    assert_eq!((bad.values[0], good.values[0]), (0.0, 300.0));
    assert_eq!((bad.tick, good.tick), (299, 299));
    // The first time, the second, the fourth and so on, up to 256.
    assert_eq!(log.matches("WARN").count(), 9, "{log}");
    // A press of a key that is still held was not lost.
    let outcome = step(&mut scripts, "item", &mut bad, &["reload"]);
    assert_eq!(names(&outcome), ["reload"]);
}

#[test]
fn a_press_waits_while_a_script_rests() {
    let mut scripts = scripts(&[("item", GREEDY), ("good", GOOD)]);
    let mut state = scripts.start("item", 0, 0).unwrap();
    let mut good = scripts.start("good", 0, 0).unwrap();
    let mut run = |i: u32, actions: &[&str]| {
        scripts.begin(TICK * i);
        step(&mut scripts, "good", &mut good, &[]);
        step(&mut scripts, "item", &mut state, actions);
        state
    };
    logged(|| {
        run(0, &["light"]);
        run(1, &["light"]);
        // The second time costs a rest. Someone presses the other key meanwhile.
        let waiting = run(2, &["fire"]);
        assert_eq!((waiting.values[0], waiting.tick), (0.0, 2));
        let done = run(3, &["fire"]);
        assert_eq!((done.values[0], done.tick), (1.0, 3));
        assert_eq!(run(4, &["fire"]).values[0], 1.0);
    });
    assert_eq!(good.values[0], 5.0);
}

#[test]
fn rests_grow_until_it_has_worked_for_a_while() {
    let mut scripts = scripts(&[("item", GREEDY)]);
    let mut state = scripts.start("item", 0, 0).unwrap();
    let mut i = 0;
    let mut works = |actions: &[&str]| {
        i += 1;
        scripts.begin(TICK * i);
        !step(&mut scripts, "item", &mut state, actions)
            .messages
            .is_empty()
    };
    let log = logged(|| {
        let mut rest = || {
            works(&["light"]);
            (1..).find(|_| works(&[])).unwrap()
        };
        assert_eq!([(); 4].map(|()| rest()), [1, 2, 6, 14]);
    });
    // The first, second and fourth time.
    assert_eq!(log.matches("WARN").count(), 3, "{log}");
    logged(|| {
        assert!((0..1000).all(|_| works(&[])));
        works(&["light"]);
        assert!(works(&[]));
    });
}

#[test]
fn a_script_that_starts_by_chance_or_loses_its_function_works_again() {
    let chance = GREEDY.replace("'works', 0", "'works', math.random()");
    let lost = "function step() tell('works') step = nil end";
    let mut scripts = scripts(&[("chance", &chance), ("lost", lost)]);
    let first = scripts.start("chance", 0, 0).unwrap();
    let (mut state, mut other) = (first, scripts.start("lost", 0, 0).unwrap());
    let mut run = |i: u32, item: &str, state: &mut ItemState, actions: &[&str]| {
        scripts.begin(TICK * i);
        !step(&mut scripts, item, state, actions).messages.is_empty()
    };
    logged(|| {
        assert!(!run(0, "chance", &mut state, &["light"]));
        assert!(run(1, "chance", &mut state, &[]));
        assert!(run(2, "lost", &mut other, &[]));
        assert!(!run(3, "lost", &mut other, &[]));
        assert!(run(4, "lost", &mut other, &[]));
    });
    let again = scripts.start("chance", 0, 0).unwrap();
    assert_eq!(again.values, first.values);
}

#[test]
fn a_script_that_never_ends_hardly_delays_the_game() {
    let endless = "function step() while true do pcall(error) end end";
    let times = Times {
        call: Duration::from_millis(1),
        ..LONG
    };
    let (mut scripts, errors) = with_errors(&[("item", endless), ("good", GOOD)], times);
    assert!(errors.is_empty(), "{errors:?}");
    let mut good = scripts.start("good", 0, 0).unwrap();
    let mut state = scripts.start("item", 0, 0).unwrap();
    let before = state;
    let log = logged(|| {
        let start = Instant::now();
        for i in 0..1000 {
            scripts.begin(TICK * i);
            step(&mut scripts, "item", &mut state, &[]);
        }
        // As many calls would take longer than this, however fast the computer.
        assert!(start.elapsed() < Duration::from_millis(900));
    });
    assert!(log.contains("it took too long"), "{log}");
    assert_eq!(state.values, before.values);
    scripts.begin(TICK * 1001);
    step(&mut scripts, "good", &mut good, &[]);
    assert_eq!(good.values[0], 1.0);
}

#[test]
fn a_script_works_again_after_a_limit() {
    let code = "state('steps', 0) function step(now)
        if now == 1 then while true do end end
        set('steps', get('steps') + 1)
    end";
    let times = Times {
        call: Duration::from_millis(100),
        ..LONG
    };
    let (mut scripts, _) = with_errors(&[("item", code)], times);
    let mut state = scripts.start("item", 0, 0).unwrap();
    logged(|| {
        for i in 0..10 {
            scripts.begin(TICK * i);
            step(&mut scripts, "item", &mut state, &[]);
        }
    });
    // Only the second step is missing.
    assert_eq!(state.values[0], 9.0);
}

#[test]
fn nothing_runs_when_the_time_is_over_until_the_next_step() {
    let times = Times {
        step: Duration::from_nanos(1),
        ..LONG
    };
    let (mut scripts, _) = with_errors(&[("item", GOOD)], times);
    let mut state = scripts.start("item", 0, 0).unwrap();
    let log = logged(|| {
        for i in 0..3 {
            scripts.begin(TICK * i);
            for _ in 0..5 {
                step(&mut scripts, "item", &mut state, &[]);
            }
        }
    });
    assert_eq!((state.values[0], state.tick), (3.0, 14));
    // The first and the second time.
    assert_eq!(log.matches("item scripts are too slow").count(), 2, "{log}");
}
