// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What happens to view scripts whose files change while the game runs.

mod common;

use common::{LONG, logged, scripts, with_errors};
use std::time::{Duration, Instant};
use view_scripts::{Form, Known, Times, ViewScripts};

const BROKEN: &str = "function draw(";

/// Draws this word, and how often this script did so since it was loaded.
fn draws(word: &str) -> String {
    format!("local n = 0 function draw() n += 1 draw_text('top', '{word} ' .. n) end")
}

/// The files of these errors.
fn reload(scripts: &mut ViewScripts, files: &[(&str, &str)]) -> Vec<String> {
    let files = files.iter();
    let files = files.map(|(file, source)| (file.to_string(), source.to_string()));
    let errors = scripts.reload(files.collect());
    errors.into_iter().map(|error| error.file).collect()
}

fn shown(scripts: &ViewScripts) -> Vec<&str> {
    let texts = scripts.shapes().filter_map(|shape| match &shape.form {
        Form::Text { text, .. } => Some(text.as_str()),
        Form::Box { .. } => None,
    });
    texts.collect()
}

fn run(scripts: &mut ViewScripts, step: u32) {
    scripts.run(Known::default(), Duration::from_millis(17) * step);
}

fn files(scripts: &ViewScripts) -> Vec<&str> {
    scripts.files().collect()
}

#[test]
fn only_a_changed_script_is_replaced_and_its_picture_stays_until_then() {
    let (a, b, new) = (draws("a"), draws("b"), draws("new"));
    let mut scripts = scripts(&[&a, &b]);
    run(&mut scripts, 0);
    let files = [("0.luau", &*a), ("1.luau", &*new), ("2.luau", &*a)];
    assert!(reload(&mut scripts, &files).is_empty());
    assert_eq!(shown(&scripts), ["a 1", "b 1"]);
    run(&mut scripts, 1);
    assert_eq!(shown(&scripts), ["a 2", "new 1", "a 1"]);
    assert!(reload(&mut scripts, &files).is_empty());
    run(&mut scripts, 2);
    assert_eq!(shown(&scripts), ["a 3", "new 2", "a 2"]);
}

#[test]
fn a_mistake_is_told_once_and_the_script_from_before_goes_on() {
    let good = draws("good");
    let (mut scripts, errors) = with_errors(&[&good, BROKEN], LONG);
    assert_eq!(errors.len(), 1);
    run(&mut scripts, 0);
    for bad in [BROKEN, "local a = 1"] {
        let files = [("0.luau", bad), ("1.luau", BROKEN)];
        assert_eq!(reload(&mut scripts, &files), ["0.luau"]);
        assert!(reload(&mut scripts, &files).is_empty());
    }
    run(&mut scripts, 1);
    assert_eq!(shown(&scripts), ["good 2"]);
    let new = draws("new");
    let files = [("0.luau", &*new), ("1.luau", &*good)];
    assert!(reload(&mut scripts, &files).is_empty());
    run(&mut scripts, 2);
    assert_eq!(shown(&scripts), ["new 1", "good 1"]);
}

#[test]
fn scripts_keep_the_order_of_their_files_and_missing_ones_their_place() {
    let text = draws("x");
    let mut scripts = scripts(&[]);
    let list = |names: &[&'static str]| -> Vec<_> {
        let names = names.iter();
        names.map(|name| (*name, &*text)).collect()
    };
    assert!(reload(&mut scripts, &list(&["b.luau", "d.luau", "f.luau"])).is_empty());
    assert!(
        reload(
            &mut scripts,
            &list(&["a.luau", "b.luau", "c.luau", "f.luau"])
        )
        .is_empty()
    );
    let all = ["a.luau", "b.luau", "d.luau", "c.luau", "f.luau"];
    assert_eq!(files(&scripts), all);
    assert!(reload(&mut scripts, &[]).is_empty());
    assert_eq!(files(&scripts), all);
    let sorted = ["a.luau", "b.luau", "c.luau", "d.luau", "f.luau"];
    assert!(reload(&mut scripts, &list(&sorted)).is_empty());
    assert_eq!(files(&scripts), sorted);
}

#[test]
fn a_file_with_the_same_name_takes_the_place_of_a_missing_one() {
    let (package, own) = ("packages/x/view-scripts/hud.luau", "view-scripts/hud.luau");
    let (a, b) = (draws("a"), draws("b"));
    let mut scripts = scripts(&[]);
    assert!(reload(&mut scripts, &[(package, &a)]).is_empty());
    for (step, file, text, shows) in [(0, own, &b, "b 1"), (1, package, &a, "a 1")] {
        assert!(reload(&mut scripts, &[(file, text)]).is_empty());
        assert_eq!(files(&scripts), [file]);
        run(&mut scripts, step);
        assert_eq!(shown(&scripts), [shows]);
    }
}

#[test]
fn whoever_was_next_is_still_next() {
    // One call always begins, and uses all the time.
    let times = Times {
        step: Duration::from_nanos(1),
        ..LONG
    };
    let texts = ["a", "b", "c"].map(draws);
    let (mut scripts, _) = with_errors(&[&texts[0], &texts[1]], times);
    run(&mut scripts, 0);
    assert_eq!(shown(&scripts), ["a 1"]);
    let files = [
        ("-.luau", &*texts[2]),
        ("0.luau", &*texts[0]),
        ("1.luau", &*texts[1]),
    ];
    assert!(reload(&mut scripts, &files).is_empty());
    run(&mut scripts, 1);
    assert_eq!(shown(&scripts), ["a 1", "b 1"]);
    run(&mut scripts, 2);
    assert_eq!(shown(&scripts), ["c 1", "a 1", "b 1"]);
}

#[test]
fn a_new_script_does_not_rest_for_the_one_before() {
    let bad = "function draw() error('no') end";
    let mut scripts = scripts(&[bad]);
    logged(|| (0..100).for_each(|step| run(&mut scripts, step)));
    let new = draws("new");
    assert!(reload(&mut scripts, &[("0.luau", &new)]).is_empty());
    run(&mut scripts, 100);
    assert_eq!(shown(&scripts), ["new 1"]);
}

#[test]
fn a_script_that_loads_forever_holds_up_the_game_only_for_a_moment() {
    let endless = "function draw() end while true do end";
    let good = draws("good");
    let mut scripts = scripts(&[]);
    let start = Instant::now();
    let list = [("a.luau", endless), ("b.luau", &*good)];
    assert_eq!(reload(&mut scripts, &list), ["a.luau"]);
    // Loading them before a game would take a second.
    assert!(start.elapsed() < Duration::from_millis(900));
    // The computer may only have been busy, so it is tried again.
    assert_eq!(reload(&mut scripts, &list), ["a.luau"]);
    assert_eq!(files(&scripts), ["b.luau"]);
}
