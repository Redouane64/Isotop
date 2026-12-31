// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The file in which a game adds settings.

use std::time::Duration;

use crate::{Shape, Target};
use settings::{GameSettings, Setting, Settings, Value};

const ALL: &str = "[a]
label = 'A'
usual = true
[b]
usual = 'c'
choices = { c = 'C' , d = 'D' }
[e]
usual = 1.0
from = 0
to = 2
step = 0.1
[f]
usual = 'g'
[volume]
usual = 0.5
from = 0.1
to = 0.9
[language]
choices = { de = 'Deutsch' }
[renderer]
label = 'R'
";

pub const GAME_SETTINGS: Target = Target {
    name: "game-settings",
    readers: &["settings::file::GameSettings::read"],
    shape: Shape::Text(&[
        "=",
        "[volume]",
        "[renderer]",
        "[text-size]",
        "[A]",
        "usual",
        "from",
        "to",
        "step",
        "choices",
        "true",
        "''",
        "\"\\n\"",
        "0",
        "-1",
        "1e-300",
        "1e300",
        "nan",
        "inf",
        "9223372036854775807",
        "{}",
        "{ a = 'A' }",
        "a.a.a.a.a.a.a.a.",
    ]),
    seeds: || vec![ALL.into()],
    max_len: 8192,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(5),
    run: |input| match GameSettings::read(input) {
        Ok(game) => {
            check(Settings::new(game));
            true
        }
        Err(error) => {
            assert!(!error.message.is_empty() && error.message.chars().count() <= 4000);
            assert!(!error.message.contains(char::is_control));
            false
        }
    },
};

/// Every setting takes the values that it says it can have.
fn check(mut settings: Settings) {
    let all: Vec<(String, Setting)> = settings
        .list()
        .map(|listed| (listed.name.into(), listed.setting))
        .collect();
    assert!((12..=12 + 64).contains(&all.len()));
    for (name, setting) in all {
        let values = match setting {
            Setting::Switch(is_on) => vec![Value::Switch(!is_on)],
            Setting::Number {
                value,
                min,
                max,
                step,
            } => {
                assert!(min < max && step > 0.0 && (min..=max).contains(&value));
                vec![Value::Number(min + (max - min) / 2.0)]
            }
            Setting::Choice { value, choices } => {
                assert!(choices.iter().any(|(choice, _)| *choice == value));
                let values = choices.into_iter();
                values.map(|(choice, _)| Value::Text(choice)).collect()
            }
            Setting::Text { value, max_chars } => {
                assert!(value.chars().count() <= max_chars);
                vec![Value::Text("a".repeat(max_chars))]
            }
        };
        for value in values {
            settings.set(&name, value).unwrap();
        }
    }
}
