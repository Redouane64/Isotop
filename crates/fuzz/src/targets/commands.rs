// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The input of commands, which editors, scripts and agents send as JSON.

use crate::{Shape, Target};
use commands::{Call, Command, Commands, Context, Error, MAX_BYTES};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Duration;

/// Something of every kind that a command can ask for.
#[derive(Serialize, Deserialize, JsonSchema)]
struct Everything {
    /// A name.
    name: String,
    /// A share.
    #[schemars(range(min = 0.0, max = 1.0))]
    share: f64,
    /// A small number.
    #[serde(default)]
    small: u8,
    /// A large number.
    #[serde(default)]
    large: i64,
    /// Points.
    #[serde(default)]
    points: Vec<[f32; 3]>,
    /// Numbers by name.
    #[serde(default)]
    numbers: BTreeMap<String, u32>,
    /// A shape.
    shape: Option<Solid>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Solid {
    Ball { radius: f32 },
    Box { size: [f32; 3], hollow: bool },
}

pub const INPUT: Target = Target {
    name: "command_input",
    readers: &["commands::Commands::run", "commands::schema::parse"],
    // Spaces between all tokens make each of them a word to damage.
    shape: Shape::Text(&[
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "null",
        "true",
        "false",
        "\"\"",
        "\"name\"",
        "\"kind\"",
        "\"ball\"",
        "\"box\"",
        "\"other\"",
        "\"\\u0000\"",
        "\"é\\n\"",
        "18446744073709551615",
        "-9223372036854775809",
        "256",
        "1.5",
        "1e999",
    ]),
    seeds: || {
        vec![
            r#"{ "name" : "a" , "share" : 0.5 , "small" : 255 , "large" : -5 ,
"points" : [ [ 1 , 2 , 3 ] , [ 0.5 , 0 , -1 ] ] , "numbers" : { "a" : 1 , "b" : 2 } ,
"shape" : { "kind" : "box" , "size" : [ 1 , 2 , 3 ] , "hollow" : true } }"#
                .into(),
            r#"{ "name" : "b" , "share" : 1 , "shape" : { "kind" : "ball" , "radius" : 2 } }"#
                .into(),
        ]
    },
    // The largest input that is accepted, and some that are not.
    max_len: 1_200_000,
    max_memory: 256 << 20,
    max_time: Duration::from_secs(10),
    run,
};

fn run(input: &[u8]) -> bool {
    thread_local! {
        static COMMANDS: RefCell<Option<Commands>> = const { RefCell::new(None) };
    }
    let text = input;
    let input = match commands::parse(text) {
        Ok(input) => input,
        Err(error) => {
            assert!(matches!(error, Error::InvalidInput { .. }));
            assert!(error.to_string().len() < 1000);
            return false;
        }
    };
    assert!(text.len() <= MAX_BYTES);
    COMMANDS.with_borrow_mut(|commands| {
        let commands = commands.get_or_insert_with(|| {
            let echo = |_: &Context, input: Everything| Ok(input);
            let command = Command::read_only("echo", "Returns its input.", echo);
            let mut commands = Commands::default();
            commands.register(command).unwrap();
            commands
        });
        let run = |input| {
            let call = Call {
                command: "echo",
                input,
                confirmed: false,
            };
            commands.run(&mut Context::default(), call)
        };
        match run(input) {
            Ok(result) => {
                let again = run(result.clone()).expect("what it accepted is still valid");
                assert_eq!(again, result);
                true
            }
            Err(Error::InvalidInput { problems }) => {
                assert!((1..=20).contains(&problems.len()));
                false
            }
            Err(error) => panic!("unexpected error: {error}"),
        }
    })
}
