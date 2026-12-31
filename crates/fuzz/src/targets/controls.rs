// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text files about the actions of a game, and about what a player changed.

use std::collections::HashSet;
use std::time::Duration;

use crate::{Shape, Target};
use controls::{Controls, Effect, Key, MAX_ACTIONS, MAX_OWN};
use project::ShortName;
use requests::Request;

const ACTIONS: &str = "[a]
label = 'A'
keys = ['G', 'mouse right', 'controller south']
[b]
keys = ['Space', 'Up']
does = 'next-camera'
[c]
keys = ['F5']
request = 'save quick'
changeable = false
[d]
";
/// Also actions, and changes to those of the engine.
const CHANGES: &str = "[Isotope]
jump = ['E', 'controller east']
use = []
duck = ['wheel up']
";
const OTHER_CHANGES: &str = "[a]
jump = ['G']
back = ['W', 'S', 'numpad +']
[Isotope]
";

pub const CONTROLS: Target = Target {
    name: "controls",
    readers: &[
        "controls::file::Controls::read",
        "controls::player::Controls::with_changes",
    ],
    shape: Shape::Text(&[
        "=",
        "[a]",
        "[jump]",
        "[Isotope]",
        "jump",
        "'jump'",
        "'duck'",
        "['Space']",
        "['Escape']",
        "'W'",
        "'numpad 0'",
        "'press a'",
        "'quit'",
        "changeable",
        "false",
        "{",
        "[",
        "'",
        "\u{202e}",
        "\\n",
    ]),
    seeds: || vec![ACTIONS.into(), CHANGES.into(), OTHER_CHANGES.into()],
    max_len: (64 << 10) + 100,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(5),
    run: |input| {
        let name = ShortName::new("a");
        let changed = [None, name.as_ref()].map(|name| {
            let usual = Controls::default();
            let changed = usual.with_changes(name, input);
            check(&changed);
            assert_eq!(changed.actions().count(), usual.actions().count());
            changed != usual
        });
        match Controls::read(input) {
            Ok(controls) => {
                check(&controls);
                check(&controls.with_changes(None, CHANGES.as_bytes()));
                return true;
            }
            Err(error) => {
                assert!(!error.message.is_empty() && error.message.chars().count() <= 700);
                assert!(!error.message.contains(char::is_control));
            }
        }
        changed.contains(&true)
    },
};

fn check(controls: &Controls) {
    assert!(controls.actions().count() <= MAX_ACTIONS && controls.own().count() <= MAX_OWN);
    let mut keys = HashSet::new();
    for (_, action) in controls.actions() {
        assert!(!action.label.contains(char::is_control));
        for key in &action.keys {
            assert!(Key::new(key.name()) == Some(*key) && keys.insert(*key));
        }
        match &action.effect {
            Effect::Own(number) => assert!(usize::from(*number) < MAX_OWN),
            Effect::Asks(request) => assert!(!matches!(request, Request::Press(_))),
            Effect::Engine(_) => {}
        }
    }
}
