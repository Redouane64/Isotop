// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeMap;

use commands::{Call, Command, Commands, Context, Error, MAX_BYTES, Problem, RegisterError, parse};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Stands for a module: it only fills in `Commands`.
#[allow(dead_code)] // Most input fields are here to be checked, not used.
mod map_module {
    use super::*;

    pub struct Map {
        pub rooms: Vec<String>,
    }

    #[derive(Deserialize, JsonSchema)]
    struct AddRoom {
        /// Name of the room, unique | short.
        name: String,
        /// Size in blocks.
        size: Size,
        /// How many copies to add.
        #[serde(default = "one")]
        #[schemars(range(min = 1, max = 8))]
        copies: u8,
        /// Light in the room.
        #[serde(default)]
        light: Option<Light>,
        /// Texture of each wall.
        #[serde(default)]
        walls: BTreeMap<String, Wall>,
        /// Door positions.
        #[serde(default)]
        doors: Vec<f32>,
        /// Seed for the decoration.
        #[serde(default)]
        #[schemars(range(max = 9_007_199_254_740_992_u64))]
        seed: u64,
        /// Height above the ground.
        #[serde(default)]
        height: i64,
        /// Shape of the roof.
        #[serde(default)]
        roof: Option<Roof>,
        /// Size of the cellar.
        #[serde(default)]
        cellar: Option<Size>,
    }

    fn one() -> u8 {
        1
    }

    #[derive(Deserialize, JsonSchema)]
    struct Size {
        /// Blocks from west to east.
        width: u32,
        /// Blocks from north to south.
        depth: u32,
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Light {
        Lamp { power: f32 },
        Window { side: String },
        Sky,
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    enum Roof {
        Flat,
        Dome(f32),
        Slope(f32),
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    enum Wall {
        Brick,
        Wood,
    }

    #[derive(Serialize, JsonSchema)]
    struct Rooms {
        /// Rooms now in the map.
        rooms: Vec<String>,
    }

    #[derive(Deserialize, JsonSchema)]
    struct Nothing {}

    pub fn register(commands: &mut Commands) -> Result<(), RegisterError> {
        commands.register(Command::changes_project(
            "add-room",
            "Adds rooms to the map.",
            |context: &mut Context, input: AddRoom| {
                let map = context.get_mut::<Map>()?;
                for _ in 0..input.copies {
                    map.rooms.push(input.name.clone());
                }
                Ok(Rooms {
                    rooms: map.rooms.clone(),
                })
            },
        ))?;
        commands.register(Command::read_only(
            "show-rooms",
            "Shows the rooms of the map.",
            |context: &Context, _: Nothing| {
                Ok(Rooms {
                    rooms: context.get::<Map>()?.rooms.clone(),
                })
            },
        ))?;
        commands.register(Command::needs_confirmation(
            "delete-map",
            "Deletes the map for good.",
            |context: &mut Context, _: Nothing| {
                context.get_mut::<Map>()?.rooms.clear();
                Ok(())
            },
        ))
    }
}

use map_module::Map;

fn setup() -> (Commands, Context) {
    let mut commands = Commands::default();
    map_module::register(&mut commands).unwrap();
    let mut context = Context::default();
    context.insert(Map {
        rooms: vec!["hall".into()],
    });
    (commands, context)
}

fn run(command: &str, input: Value) -> Result<Value, Error> {
    let (commands, mut context) = setup();
    commands.run(
        &mut context,
        Call {
            command,
            input,
            confirmed: false,
        },
    )
}

/// The fields and expected values reported for a wrong `add-room` input.
fn problems(changes: Value) -> Vec<Problem> {
    let mut input = json!({ "name": "attic", "size": { "width": 4, "depth": 4 } });
    for (name, value) in changes.as_object().unwrap() {
        input[name] = value.clone();
    }
    match run("add-room", input) {
        Err(Error::InvalidInput { problems }) => problems,
        other => panic!("expected invalid input, got {other:?}"),
    }
}

fn problem(field: &str, expected: &str, found: &str) -> Problem {
    Problem {
        field: field.into(),
        expected: expected.into(),
        found: found.into(),
    }
}

#[test]
fn a_module_adds_commands_that_are_listed_and_run() {
    let list = run("list-commands", json!({})).unwrap();
    let list = list["commands"].as_array().unwrap();
    let names: Vec<_> = list.iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["add-room", "delete-map", "list-commands", "show-rooms"]
    );

    assert_eq!(list[0]["description"], "Adds rooms to the map.");
    assert_eq!(list[0]["effect"], "changes_project");
    let input = &list[0]["input_schema"];
    assert_eq!(input["type"], "object");
    assert_eq!(input["additionalProperties"], false);
    assert_eq!(input["required"], json!(["name", "size"]));
    assert_eq!(
        input["properties"]["copies"],
        json!({
            "type": "integer", "format": "uint8", "minimum": 1, "maximum": 8,
            "default": 1, "description": "How many copies to add."
        })
    );
    assert_eq!(
        list[0]["result_schema"]["properties"]["rooms"]["type"],
        "array"
    );
}

#[test]
fn text_is_limited_before_it_is_read() {
    assert_eq!(parse(br#"{ "a": [1] }"#), Ok(json!({ "a": [1] })));
    let expected = |text: &[u8]| match parse(text) {
        Err(Error::InvalidInput { problems }) => problems[0].expected.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(expected(b"{"), "JSON");
    assert_eq!(expected(b"\xff"), "JSON");
    assert_eq!(expected("[".repeat(100_000).as_bytes()), "JSON");
    let mut text = vec![b' '; MAX_BYTES];
    text[0] = b'1';
    assert_eq!(parse(&text), Ok(json!(1)));
    text.push(b' ');
    assert_eq!(expected(&text), "at most 1048576 bytes and 32 levels");
}

#[test]
fn a_failure_says_only_what_is_known() {
    let failed = |error| serde_json::to_value(error).unwrap();
    assert_eq!(
        failed(Error::failed("no")),
        json!({ "error": "failed", "message": "no" })
    );
    let error = Error::Failed {
        message: "no".into(),
        file: Some("a.map".into()),
        line: Some(3),
        fix: Some("yes".into()),
    };
    assert_eq!(error.to_string(), "a.map, line 3: no");
    let all =
        json!({ "error": "failed", "message": "no", "file": "a.map", "line": 3, "fix": "yes" });
    assert_eq!(failed(error), all);
}

#[test]
fn valid_input_changes_the_state_and_uses_defaults() {
    let (commands, mut context) = setup();
    let input = json!({
        "name": "attic", "size": { "width": 4, "depth": 4 }, "walls": { "north": "wood" },
        "light": { "kind": "lamp", "power": 2 }, "doors": [1, 2.5], "cellar": null
    });
    let call = Call {
        command: "add-room",
        input,
        confirmed: false,
    };
    let result = commands.run(&mut context, call);
    assert_eq!(result, Ok(json!({ "rooms": ["hall", "attic"] })));
    assert_eq!(context.get::<Map>().unwrap().rooms, ["hall", "attic"]);
}

#[test]
fn wrong_input_names_the_field_and_the_expected_value() {
    let whole = "a whole number from 0 to 4294967295";
    assert_eq!(
        problems(json!({ "name": 5 })),
        [problem("name", "text", "5")]
    );
    assert_eq!(
        problems(json!({ "size": { "width": "x", "depth": 5e9 } })),
        [
            problem("size.width", whole, "\"x\""),
            problem("size.depth", whole, "5000000000.0")
        ]
    );
    assert_eq!(
        problems(json!({ "size": { "width": 1 } })),
        [problem("size.depth", whole, "nothing")]
    );
    assert_eq!(
        problems(json!({ "size": { "width": 1, "depth": 1, "height": 1 } })),
        [problem(
            "size.height",
            "only the fields width, depth",
            "an unknown field"
        )]
    );
    assert_eq!(
        problems(json!({ "cellar": { "width": 1, "depth": 1, "deep": 1 } })),
        [problem(
            "cellar.deep",
            "only the fields width, depth",
            "an unknown field"
        )]
    );
    assert_eq!(
        problems(json!({ "copies": 9 })),
        [problem("copies", "a whole number from 1 to 8", "9")]
    );
    assert_eq!(
        problems(json!({ "copies": 1.5 })),
        [problem("copies", "a whole number from 1 to 8", "1.5")]
    );
    assert_eq!(
        problems(json!({ "doors": [1, 1e300] })),
        [problem("doors[1]", "a number", "1e+300")]
    );
    assert_eq!(
        problems(json!({ "walls": { "north": "mud" } })),
        [problem("walls.north", "\"brick\" or \"wood\"", "\"mud\"")]
    );
    // Just past the limits, where `f64` would round.
    assert_eq!(
        problems(json!({ "seed": 9_007_199_254_740_993_u64 })),
        [problem(
            "seed",
            "a whole number from 0 to 9007199254740992",
            "9007199254740993"
        )]
    );
    assert_eq!(
        problems(json!({ "height": 9_223_372_036_854_775_808_u64 })),
        [problem(
            "height",
            "a whole number from -9223372036854775808 to 9223372036854775807",
            "9223372036854775808"
        )]
    );
}

#[test]
fn problems_in_a_choice_point_at_the_closest_option() {
    assert_eq!(
        problems(json!({ "light": { "kind": "lamp", "power": "high" } })),
        [problem("light.power", "a number", "\"high\"")]
    );
    assert_eq!(
        problems(json!({ "light": { "kind": "sun" } })),
        [problem(
            "light.kind",
            "\"lamp\" or \"window\" or \"sky\"",
            "\"sun\""
        )]
    );
    assert_eq!(
        problems(json!({ "light": { "kind": "lamp" } })),
        [problem("light.power", "a number", "nothing")]
    );
    assert_eq!(
        problems(json!({ "light": { "kind": "sky", "power": 1 } })),
        [problem(
            "light.power",
            "only the fields kind",
            "an unknown field"
        )]
    );
    assert_eq!(
        problems(json!({ "roof": { "slop": 1 } })),
        [problem(
            "roof",
            "only the fields dome or only the fields slope or null",
            "an object"
        )]
    );
    assert_eq!(
        problems(json!({ "light": 3 })),
        [problem("light", "an object or null", "3")]
    );
}

#[test]
fn values_only_the_type_can_refuse_still_name_the_field() {
    #[derive(Deserialize, JsonSchema)]
    struct Connect {
        /// Address of the server.
        _address: std::net::Ipv4Addr,
    }
    let mut commands = Commands::default();
    let command = Command::read_only("connect", "Connects.", |_: &Context, _: Connect| Ok(()));
    commands.register(command).unwrap();
    let call = Call {
        command: "connect",
        input: json!({ "_address": "x" }),
        confirmed: false,
    };
    let Err(Error::InvalidInput { problems }) = commands.run(&mut Context::default(), call) else {
        panic!("a bad address was accepted");
    };
    assert_eq!(problems[0].field, "_address");
}

#[test]
fn hostile_input_is_refused_with_short_errors() {
    for input in [json!(null), json!([]), json!("x")] {
        let expected = Error::InvalidInput {
            problems: vec![Problem {
                found: if input.is_array() {
                    "a list".into()
                } else {
                    input.to_string()
                },
                ..problem("input", "an object", "")
            }],
        };
        assert_eq!(run("add-room", input), Err(expected));
    }

    let mut deep = json!(1);
    for _ in 0..100 {
        deep = json!([deep]);
    }
    let limits = "at most 1048576 bytes and 32 levels";
    assert_eq!(problems(json!({ "doors": deep }))[0].expected, limits);
    assert_eq!(
        problems(json!({ "name": "x".repeat(2_000_000) }))[0].expected,
        limits
    );
    assert_eq!(
        problems(json!({ "doors": vec![1; 1_000_000] }))[0].expected,
        limits
    );

    let long = "é".repeat(100_000);
    let error = run("add-room", json!({ &long: 1, "name": [], "size": long })).unwrap_err();
    assert!(error.to_string().len() < 1000, "{error}");
    let error = run(&long, json!({})).unwrap_err();
    assert!(error.to_string().len() < 1000, "{error}");
    assert_eq!(problems(json!({ "doors": vec!["x"; 1000] })).len(), 20);

    let error = run("show-rooms", json!({ "x\nname": 1 })).unwrap_err();
    assert_eq!(error.to_string().lines().count(), 1, "{error}");
}

#[test]
fn confirmation_is_enforced() {
    let (commands, mut context) = setup();
    let mut call = |input, confirmed| {
        let result = commands.run(
            &mut context,
            Call {
                command: "delete-map",
                input,
                confirmed,
            },
        );
        (result, context.get::<Map>().unwrap().rooms.len())
    };
    let refusal = Error::NeedsConfirmation {
        command: "delete-map".into(),
        reason: None,
    };
    assert_eq!(call(json!({}), false), (Err(refusal), 1));
    // Nobody is asked to confirm a call that can't run.
    let (result, rooms) = call(json!({ "confirmed": true }), false);
    assert!(
        matches!(result, Err(Error::InvalidInput { .. })),
        "{result:?}"
    );
    assert_eq!(rooms, 1);
    assert_eq!(call(json!({}), true), (Ok(json!(null)), 0));
}

#[test]
fn a_command_can_find_out_that_it_needs_a_confirmation() {
    #[derive(Deserialize, JsonSchema)]
    struct Nothing {}
    let remove = |context: &mut Context, _: Nothing, confirmed: bool| {
        let rooms = &mut context.get_mut::<Map>()?.rooms;
        if !rooms.is_empty() && !confirmed {
            return Err(Error::NeedsConfirmation {
                command: "clear".into(),
                reason: Some("it has rooms".into()),
            });
        }
        rooms.clear();
        Ok(())
    };
    let mut commands = Commands::default();
    let command = Command::may_need_confirmation("clear", "Removes the rooms.", remove);
    commands.register(command).unwrap();
    let (_, mut context) = setup();
    let mut call = |confirmed| {
        let call = Call {
            command: "clear",
            input: json!({}),
            confirmed,
        };
        commands.run(&mut context, call)
    };
    let error = call(false).unwrap_err().to_json();
    assert_eq!(error["error"], "needs_confirmation");
    let message = "clear must be confirmed by the user before it runs: it has rooms";
    assert_eq!(error["message"], message);
    call(true).unwrap();
    call(false).unwrap();
}

#[test]
fn errors_are_json() {
    let to_json = |error: Error| serde_json::to_value(error).unwrap();
    assert_eq!(
        to_json(run("fly", json!({})).unwrap_err()),
        json!({ "error": "unknown_command", "command": "fly" })
    );
    assert_eq!(
        to_json(run("show-rooms", json!({ "x": 1 })).unwrap_err()),
        json!({ "error": "invalid_input", "problems": [
            { "field": "x", "expected": "no fields", "found": "an unknown field" }
        ]})
    );
}

#[test]
fn missing_state_is_an_error() {
    let (commands, _) = setup();
    let call = Call {
        command: "show-rooms",
        input: json!({}),
        confirmed: false,
    };
    let error = commands.run(&mut Context::default(), call).unwrap_err();
    assert!(
        matches!(&error, Error::Failed { message, .. } if message.contains("Map")),
        "{error}"
    );
}

#[test]
fn commands_that_callers_could_not_use_are_refused() {
    #[derive(Deserialize, JsonSchema)]
    struct Undocumented {
        _size: u8,
    }
    #[derive(Deserialize, JsonSchema)]
    struct Endless {
        /// The next one.
        _next: Option<Box<Endless>>,
    }
    #[derive(Deserialize, JsonSchema)]
    struct Unchecked {
        /// Only letters.
        #[schemars(regex(pattern = "^[a-z]+$"))]
        _name: String,
    }
    #[derive(Deserialize, JsonSchema)]
    #[serde(tag = "kind")]
    enum Shape {
        Round,
    }
    #[derive(Deserialize, JsonSchema)]
    struct Flattened {
        /// Size of the shape.
        _size: u8,
        #[serde(flatten)]
        _shape: Shape,
    }
    #[track_caller]
    fn register<I: serde::de::DeserializeOwned + JsonSchema>(name: &str, about: &str) -> String {
        let command = Command::read_only(name, about, |_: &Context, _: I| Ok(()));
        Commands::default()
            .register(command)
            .unwrap_err()
            .to_string()
    }
    type Any = BTreeMap<String, Value>;

    for name in ["", "Add", "a b", "-a", "a.b", &"a".repeat(65)] {
        assert!(
            register::<Any>(name, "Does it.").contains("must be 1 to 64"),
            "{name}"
        );
    }
    assert!(register::<Any>("list-commands", "Does it.").contains("already registered"));
    assert!(register::<Any>("x", " ").contains("no description"));
    assert!(register::<String>("x", "Does it.").contains("named fields"));
    assert!(register::<Undocumented>("x", "Does it.").contains("input._size has no description"));
    assert!(register::<Endless>("x", "Does it.").contains("contain themselves"));
    assert!(register::<Unchecked>("x", "Does it.").contains("pattern"));
    assert!(register::<Flattened>("x", "Does it.").contains("flattened enum"));
}

#[test]
fn documentation_covers_every_command() {
    let (commands, _) = setup();
    let text = commands.to_markdown();
    for line in [
        "## add-room",
        "Changes the project.",
        "| `name` | text | required | Name of the room, unique \\| short. |",
        "| `size.width` | a whole number from 0 to 4294967295 | required | Blocks from west to east. |",
        "| `copies` | a whole number from 1 to 8 | `1` | How many copies to add. |",
        "| `walls` | an object (each value: \"brick\" or \"wood\") | optional | Texture of each wall. |",
        "| `rooms` | a list (each: text) | Rooms now in the map. |",
        "## delete-map",
        "Needs confirmation.",
        "Result: null.",
        "## list-commands",
        "| `commands[].name` | text | Name to call the command by. |",
        "## show-rooms",
        "Input: an empty object.",
    ] {
        assert!(
            text.lines().any(|l| l == line),
            "missing {line:?} in:\n{text}"
        );
    }
}

#[test]
fn a_sentence_needs_no_quotes() {
    #[derive(Deserialize, JsonSchema)]
    struct Ban {
        /// Who.
        _who: String,
        /// How long.
        _minutes: Option<u32>,
        /// Why.
        _why: Option<String>,
    }
    let mut commands = Commands::empty();
    let ban = Command::read_only("ban", "Bans.", |_: &Context, _: Ban| Ok(()));
    commands.register(ban).unwrap();
    let sentence = |line| commands::line::parse_sentence(&commands, line).map(|(_, input)| input);
    let why = json!({ "_who": "a b", "_minutes": 5, "_why": "too rude, again" });
    assert_eq!(sentence("ban \"a b\" 5 too  \"rude, again\""), Ok(why));
    assert_eq!(
        sentence("ban a 5"),
        Ok(json!({ "_who": "a", "_minutes": 5 }))
    );
    assert!(sentence("ban").unwrap_err().contains("_WHO is missing"));
    let strict = commands::line::parse(&commands, "ban a 5 b c").unwrap_err();
    assert_eq!(strict, "too much; it is: ban _WHO [_MINUTES] [_WHY]");
}
