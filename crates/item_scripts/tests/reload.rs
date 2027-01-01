// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What happens to item scripts whose files change while the game runs.

mod common;

use common::{ACTIONS, LONG, keys, logged, scripts, step, value, with_errors};
use item_scripts::{ItemScripts, ItemState, Times};
use script_api::Problem;
use std::time::{Duration, Instant};

const BROKEN: &str = "function step(";

/// Says this word, and how often this script did so since it was loaded.
fn says(word: &str) -> String {
    format!("local n = 0 function step() n += 1 tell('{word}', n) end")
}

/// The files of these errors.
fn reload(scripts: &mut ItemScripts, files: &[(&str, &str)]) -> Vec<String> {
    let files = files.iter();
    let files = files.map(|(file, source)| (file.to_string(), source.to_string()));
    let errors = scripts.reload(files.collect());
    errors.into_iter().map(|error| error.file).collect()
}

fn said(scripts: &mut ItemScripts, item: &str) -> String {
    let Some(mut state) = scripts.start(item, 0, 0) else {
        return "no script".into();
    };
    let messages = step(scripts, item, &mut state, &[]).messages;
    let words = messages
        .iter()
        .map(|m| format!("{} {:?}", m.name, m.values));
    words.collect()
}

fn is(said: &str, word: &str, times: u32) {
    assert_eq!(said, format!("{word} [Number({times}.0)]"));
}

#[test]
fn only_a_changed_script_is_replaced() {
    let (a, b) = (says("a"), says("b"));
    let mut scripts = scripts(&[("a", &a), ("b", &b)]);
    is(&said(&mut scripts, "a"), "a", 1);
    is(&said(&mut scripts, "b"), "b", 1);
    let new = says("new");
    let files = [("a.luau", &*a), ("b.luau", &*new), ("c.luau", &*a)];
    assert!(reload(&mut scripts, &files).is_empty());
    is(&said(&mut scripts, "a"), "a", 2);
    is(&said(&mut scripts, "b"), "new", 1);
    is(&said(&mut scripts, "c"), "a", 1);
    assert!(reload(&mut scripts, &files).is_empty());
    is(&said(&mut scripts, "b"), "new", 2);
}

#[test]
fn a_mistake_is_told_once_and_the_script_from_before_goes_on() {
    let good = says("good");
    let mut scripts = scripts(&[("item", &good)]);
    is(&said(&mut scripts, "item"), "good", 1);
    let no_step = "state('a', 1)";
    for bad in [BROKEN, no_step] {
        assert_eq!(reload(&mut scripts, &[("item.luau", bad)]), ["item.luau"]);
        assert!(reload(&mut scripts, &[("item.luau", bad)]).is_empty());
    }
    assert!(scripts.state_names("item").is_empty());
    is(&said(&mut scripts, "item"), "good", 2);
    let new = says("new");
    assert!(reload(&mut scripts, &[("item.luau", &new)]).is_empty());
    is(&said(&mut scripts, "item"), "new", 1);
}

#[test]
fn a_mistake_from_the_start_is_not_told_again() {
    let (mut scripts, errors) = with_errors(&[("item", BROKEN)], LONG);
    assert_eq!(errors.len(), 1);
    assert!(reload(&mut scripts, &[("item.luau", BROKEN)]).is_empty());
    assert_eq!(said(&mut scripts, "item"), "no script");
    let good = says("good");
    assert!(reload(&mut scripts, &[("item.luau", &good)]).is_empty());
    is(&said(&mut scripts, "item"), "good", 1);
}

#[test]
fn a_script_goes_on_without_its_file_until_another_has_its_item() {
    let (package, own) = (
        "packages/x/item-scripts/item.luau",
        "item-scripts/item.luau",
    );
    let (a, b) = (says("a"), says("b"));
    let mut scripts = scripts(&[]);
    assert!(reload(&mut scripts, &[(package, &a)]).is_empty());
    is(&said(&mut scripts, "item"), "a", 1);
    assert!(reload(&mut scripts, &[]).is_empty());
    is(&said(&mut scripts, "item"), "a", 2);
    assert!(reload(&mut scripts, &[(package, &a)]).is_empty());
    is(&said(&mut scripts, "item"), "a", 3);

    // A broken one doesn't take over, and the one from before is no second one.
    assert_eq!(reload(&mut scripts, &[(own, BROKEN), (package, &a)]), [own]);
    is(&said(&mut scripts, "item"), "a", 4);
    // Two at once are an error for the second, which is told once.
    assert_eq!(reload(&mut scripts, &[(own, &b), (package, &a)]), [package]);
    assert!(reload(&mut scripts, &[(own, &b), (package, &a)]).is_empty());
    is(&said(&mut scripts, "item"), "b", 1);
    // Without the first, the second has the item, though its text is still the same.
    assert!(reload(&mut scripts, &[(package, &a)]).is_empty());
    is(&said(&mut scripts, "item"), "a", 1);
    assert!(reload(&mut scripts, &[(own, &b)]).is_empty());
    is(&said(&mut scripts, "item"), "b", 1);
}

#[test]
fn a_new_script_does_not_rest_for_the_one_before() {
    let limits = Times {
        call: Duration::from_millis(20),
        ..LONG
    };
    let endless = "function step() while true do end end";
    let (mut scripts, errors) = with_errors(&[("item", endless)], limits);
    assert!(errors.is_empty(), "{errors:?}");
    let log = logged(|| {
        for _ in 0..4 {
            // Long enough for every rest until now.
            scripts.begin(Duration::from_secs(1));
            said(&mut scripts, "item");
        }
    });
    assert!(log.contains("took too long"), "{log}");
    assert_eq!(said(&mut scripts, "item"), "");
    assert!(reload(&mut scripts, &[("item.luau", &says("new"))]).is_empty());
    is(&said(&mut scripts, "item"), "new", 1);
}

#[test]
fn players_go_on_with_their_numbers_and_the_actions_of_the_server() {
    let counts = |by: u32| {
        format!(
            "state('n', {by}) function step()
                if pressed('light') then set('n', get('n') + {by}) end
            end"
        )
    };
    let mut scripts = scripts(&[("item", &counts(1))]);
    scripts.set_actions(&[ACTIONS[1], ACTIONS[0]].map(String::from));
    let mut state = scripts.start("item", 0, 0).unwrap();
    let light = &["fire"]; // Its bit is now that of `light`.
    assert_eq!(keys(light), 2);
    let press = |scripts: &mut ItemScripts, state: &mut ItemState| {
        step(scripts, "item", state, &[]);
        step(scripts, "item", state, light);
        value(scripts, "item", state, "n")
    };
    assert_eq!(press(&mut scripts, &mut state), 2.0);
    assert!(reload(&mut scripts, &[("item.luau", &counts(10))]).is_empty());
    assert_eq!(press(&mut scripts, &mut state), 12.0);
    // Whoever takes it now begins with the new number.
    assert_eq!(scripts.start("item", 0, 0).unwrap().values[0], 10.0);
}

#[test]
fn a_script_that_loads_forever_holds_up_the_game_only_for_a_moment() {
    let endless = "function step() end while true do end";
    let mut scripts = scripts(&[]);
    let files = [("a.luau", endless), ("b.luau", endless)];
    let files = files.map(|(file, source)| (file.to_string(), source.to_string()));
    let good = ("c.luau".to_string(), says("good"));
    let files: Vec<_> = files.into_iter().chain([good]).collect();
    let start = Instant::now();
    let errors = scripts.reload(files.clone());
    // Loading them before a game would take longer than a second.
    assert!(start.elapsed() < Duration::from_millis(900));
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors.iter().all(|e| e.problem == Problem::TimeLimit),
        "{errors:?}"
    );
    is(&said(&mut scripts, "c"), "good", 1);
    // The computer may only have been busy, so they are tried again.
    assert_eq!(scripts.reload(files).len(), 2);
}
