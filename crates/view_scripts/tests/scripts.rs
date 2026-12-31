// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What view scripts can't do, and what happens to those that try.

mod common;

use common::{LONG, logged, scripts, with_errors};
use std::time::{Duration, Instant};
use view_scripts::{Form, Known, Times, ViewScripts};

const GOOD: &str = "function draw() draw_text('top', 'good') end";
const STEP: Duration = Duration::from_millis(17);

/// Runs so many steps.
fn run(scripts: &mut ViewScripts, steps: u32) {
    run_from(scripts, 0, steps);
}

fn run_from(scripts: &mut ViewScripts, first: u32, steps: u32) {
    for step in first..first + steps {
        scripts.run(Known::default(), STEP * step);
    }
}

fn texts(scripts: &ViewScripts) -> Vec<&str> {
    let texts = scripts.shapes().filter_map(|shape| match &shape.form {
        Form::Text { text, .. } => Some(text.as_str()),
        Form::Box { .. } => None,
    });
    texts.collect()
}

#[test]
fn a_mistake_turns_off_only_its_own_script() {
    let bad = "function draw()\n\tdraw_text('top', 'bad')\n\tif time() > 0.02 then\n\t\tdraw_text('up', 'x')\n\tend\nend";
    let mut scripts = scripts(&[bad, GOOD]);
    let log = logged(|| {
        run(&mut scripts, 2);
        assert_eq!(texts(&scripts), ["bad", "good"]);
        run_from(&mut scripts, 2, 20);
    });
    assert_eq!(texts(&scripts), ["good"]);
    assert_eq!(log.matches("WARN").count(), 1, "{log}");
    assert!(
        log.contains("0.luau:4: `draw_text`: `place` must be"),
        "{log}"
    );
}

#[test]
fn a_script_that_never_ends_hardly_delays_the_picture() {
    let endless = "function draw() while true do pcall(error) end end";
    let times = Times {
        call: Duration::from_millis(4),
        ..LONG
    };
    let (mut scripts, errors) = with_errors(&[endless, GOOD], times);
    assert!(errors.is_empty(), "{errors:?}");
    let log = logged(|| {
        let start = Instant::now();
        run(&mut scripts, 100);
        // A hundred calls would take longer than this, however fast the computer.
        assert!(start.elapsed() < Duration::from_millis(390));
    });
    assert_eq!(texts(&scripts), ["good"]);
    assert_eq!(log.matches("it took too long").count(), 1, "{log}");
}

#[test]
fn too_much_memory_turns_a_script_off() {
    let greedy = "local all = {} function draw() while true do table.insert(all, table.create(1000, 1)) end end";
    let mut scripts = scripts(&[greedy, GOOD]);
    let log = logged(|| run(&mut scripts, 2));
    assert_eq!(texts(&scripts), ["good"]);
    assert!(log.contains("too much memory"), "{log}");
}

#[test]
fn scripts_take_turns_when_there_is_no_time() {
    let count = "local n = 0 function draw() n += 1 draw_text('top', tostring(n)) end";
    // One call always begins, and uses all the time.
    let times = Times {
        step: Duration::from_nanos(1),
        ..LONG
    };
    let (mut scripts, _) = with_errors(&[count, count], times);
    run(&mut scripts, 5);
    // What was drawn stays while the other has its turn.
    assert_eq!(texts(&scripts), ["3", "2"]);
}

#[test]
fn faster_pictures_do_not_call_more_often() {
    let mut scripts =
        scripts(&["local n = 0 function draw() n += 1 draw_text('top', tostring(n)) end"]);
    for picture in 0..=240 {
        scripts.run(Known::default(), Duration::from_secs(1) * picture / 240);
    }
    let calls: u32 = texts(&scripts)[0].parse().unwrap();
    assert!((59..=61).contains(&calls), "{calls}");
}

#[test]
fn functions_of_the_server_do_not_exist() {
    let own = view_scripts::functions();
    let names = |json: serde_json::Value| -> Vec<String> {
        let list = json.as_array().unwrap().iter();
        list.map(|f| f["name"].as_str().unwrap().into()).collect()
    };
    let own = names(serde_json::to_value(own).unwrap());
    let mut only_there = names(serde_json::to_value(game_scripts::functions()).unwrap());
    only_there.retain(|name| !own.contains(name));
    assert!(only_there.len() > 30, "{only_there:?}");
    let checks = only_there.iter().map(|name| format!("{name} == nil"));
    let checks = checks.collect::<Vec<_>>().join(" and ");
    let source = format!("function draw() if {checks} then draw_text('top', 'none') end end");
    let mut scripts = scripts(&[&source]);
    run(&mut scripts, 1);
    assert_eq!(texts(&scripts), ["none"]);
}

#[test]
fn scripts_that_cannot_work_are_left_out() {
    let (mut scripts, errors) = with_errors(
        &[
            "draw_text('top', 'early') function draw() end",
            "local a = 1",
            "function draw(",
            "entity_type('a', 'b')",
            GOOD,
        ],
        LONG,
    );
    let expected = [
        "0.luau:1: `draw_text`: this only works in a function that the engine calls",
        "1.luau: it needs a function `draw`",
        "2.luau:1: ",
        "3.luau:1: attempt to call a nil value",
    ];
    assert_eq!(errors.len(), expected.len(), "{errors:?}");
    for (error, start) in errors.iter().zip(expected) {
        assert!(error.starts_with(start), "{error}");
    }
    run(&mut scripts, 1);
    assert_eq!(texts(&scripts), ["good"]);
}

#[test]
fn drawings_sounds_and_lines_have_limits() {
    let much = "function draw()
        for i = 1, 1000 do
            draw_box('middle', i, 1)
            play_sound('a')
            log('much')
        end
    end";
    let mut scripts = scripts(&[much, GOOD]);
    let log = logged(|| run(&mut scripts, 3));
    assert_eq!(scripts.shapes().count(), 128 + 1);
    assert_eq!(scripts.take_sounds().len(), 4);
    assert_eq!(scripts.take_sounds().len(), 0);
    assert_eq!(log.matches("a script says").count(), 100);
    assert_eq!(log.matches("scripts say too much").count(), 1);
}

#[test]
fn wrong_inputs_are_mistakes() {
    for (call, why) in [
        ("draw_text('top', 'a', 1e300)", "`right` must be from"),
        (
            "draw_text('top', 'a', 0, 0, 7)",
            "`size` must be from 8 to 64",
        ),
        ("draw_text('top', ('a'):rep(151))", "150 bytes"),
        (
            "draw_text('top', 'a', 0, 0, 20, vector.create(256, 0, 0))",
            "a color has",
        ),
        ("draw_box('top', -1, 1)", "`width` must be from 0"),
        (
            "draw_box('top', 1, 1, 0, 0, vector.zero, 2)",
            "`opacity` must be from 0 to 1",
        ),
        ("play_sound('../a')", "the name of a sound"),
        ("shown_text('left')", "`place` must be one of"),
        ("log(('a'):rep(1025))", "1024 bytes"),
    ] {
        let mut scripts = scripts(&[&format!("function draw() {call} end")]);
        let log = logged(|| run(&mut scripts, 1));
        assert!(log.contains(why), "{call}: {log}");
    }
    // Nothing to write is no mistake.
    let mut scripts = scripts(&["function draw() draw_text('top', ' ') end"]);
    assert_eq!(logged(|| run(&mut scripts, 2)), "");
}
