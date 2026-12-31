// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The examples in `docs/item-functions.md`, one for each function, and those of the
//! guide. All of them run here, and the list is written from here.

mod common;

use common::{from_guide, keys, logged, scripts, step, value};
use item_scripts::{Act, Input, ItemSound, ItemState, Kick, Message, Outcome, Turn};
use script_api::Value;

struct Example {
    function: &'static str,
    code: &'static str,
    /// Whether it did what it should while the player held the key `light` for 2 of 3
    /// steps, from the second on.
    works: fn(&[Outcome; 3], &ItemState) -> bool,
}

const EXAMPLES: &[Example] = &[
    Example {
        function: "act",
        code: r#"-- Holds the lantern up while the key is held.
function step(now)
	if pressed("light") then
		act("raise")
	elseif not held("light") then
		act()
	end
end"#,
        works: |[a, b, c], _| {
            a.act == Some(Act::End) && b.act == Some(Act::Begin("raise".into())) && c.act.is_none()
        },
    },
    Example {
        function: "get",
        code: r#"state("clicks", 0)

function step(now)
	if pressed("light") then
		set("clicks", get("clicks") + 1)
		if get("clicks") % 10 == 1 then
			play_sound("squeak")
		end
	end
end"#,
        works: |[a, b, c], state| {
            a.sounds.is_empty()
                && b.sounds.len() == 1
                && c.sounds.is_empty()
                && state.values[0] == 1.0
        },
    },
    Example {
        function: "held",
        code: r#"-- A drill that gets hot while it runs, and cools down.
state("heat", 0)

function step(now)
	if held("light") and get("heat") < 300 then
		set("heat", get("heat") + 2)
	else
		set("heat", math.max(get("heat") - 1, 0))
	end
end"#,
        works: |_, state| state.values[0] == 4.0,
    },
    Example {
        function: "kick",
        code: r#"function step(now)
	if pressed("light") then
		-- Up and a little to the right, for a quarter of a second.
		kick(4, -1, 0.25)
	end
end"#,
        works: |[a, b, c], _| {
            let turn = Turn {
                up: 4.0,
                left: -1.0,
            };
            let kick = Kick {
                turn,
                seconds: 0.25,
            };
            a.kick.is_none() && b.kick == Some(kick) && c.kick.is_none()
        },
    },
    Example {
        function: "play_sound",
        code: r#"function step(now)
	if pressed("light") then
		play_sound("click", 5)
	end
end"#,
        works: |[_, b, _], _| {
            let click = ItemSound {
                name: "click".into(),
                distance: 5.0,
            };
            b.sounds == [click]
        },
    },
    Example {
        function: "pressed",
        code: r#"-- Uses a key on what is in front of the player, at most twice a second.
state("ready", 0)

function step(now)
	if pressed("light") and now >= get("ready") then
		set("ready", now + 30)
		tell("unlock")
	end
end"#,
        works: |[a, b, c], state| {
            a.messages.is_empty()
                && b.messages.len() == 1
                && c.messages.is_empty()
                && state.values[0] == 31.0
        },
    },
    Example {
        function: "set",
        code: r#"-- Remembers when the key was pressed last.
state("last", 0)

function step(now)
	if pressed("light") then
		set("last", now)
	end
end"#,
        works: |_, state| state.values[0] == 1.0,
    },
    Example {
        function: "state",
        code: r#"local FULL = 100

state("charge", FULL)
state("on", 0)

function step(now)
	if held("light") then
		set("charge", FULL)
	end
end"#,
        works: |_, state| state.values[..2] == [100.0, 0.0],
    },
    Example {
        function: "tell",
        code: r#"function step(now)
	if pressed("light") then
		-- Calls told(self, "paint", player, "red", 3) on the server.
		tell("paint", "red", 3)
	end
end"#,
        works: |[_, b, _], _| {
            let paint = Message {
                name: "paint".into(),
                values: vec![Value::Text("red".into()), Value::Number(3.0)],
            };
            b.messages == [paint]
        },
    },
    Example {
        function: "tilt",
        code: r#"-- Lowers a map while the key is held.
function step(now)
	if held("light") then
		tilt(-30, 0)
	else
		tilt(0, 0)
	end
end"#,
        works: |_, state| {
            state.tilt
                == Turn {
                    up: -30.0,
                    left: 0.0,
                }
        },
    },
];

#[test]
fn every_example_works() {
    for example in EXAMPLES {
        let function = example.function;
        let log = logged(|| {
            let mut scripts = scripts(&[("item", example.code)]);
            let mut state = scripts.start("item", 5, 0).unwrap();
            let outcomes = [&[][..], &["light"], &["light"]]
                .map(|k| step(&mut scripts, "item", &mut state, k));
            let works = (example.works)(&outcomes, &state);
            assert!(works, "{function}: {outcomes:?} {state:?}");
        });
        assert!(!log.contains("WARN"), "{function}: {log}");
        let calls = format!("{function}(");
        assert!(example.code.contains(&calls), "{function} is not in it");
    }
}

#[test]
fn the_list_of_functions_is_up_to_date() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/item-functions.md");
    let start = "# Functions for item scripts\n\n\
        What the script of an item can call. [Item scripts](item-scripts.md) shows how to use \
        them. This list is made from the code: `UPDATE_DOCS=1 cargo test -p item_scripts` writes \
        it.\n\n\
        The examples are in Luau. Their project has an action `light`.\n\n";
    let example = |function: &str| {
        let mut examples = EXAMPLES.iter();
        let found = examples.find(|example| example.function == function);
        let code = found.unwrap_or_else(|| panic!("`{function}` needs an example"));
        format!("```luau\n{}\n```\n\n", code.code)
    };
    let list = item_scripts::functions().to_markdown(example);
    let list = start.to_string() + list.trim_end() + "\n";
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(path, &list).unwrap();
    }
    let written = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert!(
        written == list,
        "run UPDATE_DOCS=1 cargo test -p item_scripts"
    );
}

#[test]
fn the_torch_of_the_guide_shines_until_its_battery_is_empty() {
    let mut scripts = scripts(&[("torch", &from_guide(0))]);
    let mut state = scripts.start("torch", 0, 0).unwrap();
    let told = |on| {
        vec![Message {
            name: "torch".into(),
            values: vec![Value::Bool(on)],
        }]
    };
    let mut press = |actions: &[&str]| step(&mut scripts, "torch", &mut state, actions).messages;
    assert_eq!(press(&["light"]), told(true));
    assert_eq!(press(&["light"]), []);
    assert_eq!(press(&[]), []);
    assert_eq!(press(&["light"]), told(false));
    press(&[]);
    assert_eq!(press(&["light"]), told(true));
    let steps = (0..4000).position(|_| press(&[]) == told(false));
    // Three steps of the minute were used before, and the numbers are not exact.
    assert!((3590..3610).contains(&steps.unwrap()), "{steps:?}");
    assert_eq!(press(&["light"]), []);
}

/// What the pistol of the guide does while these actions are held in each step.
fn shots(state: &mut ItemState, steps: u32, held: impl Fn(u32) -> Vec<&'static str>) -> Vec<u32> {
    let mut scripts = scripts(&[("pistol", &from_guide(1))]);
    let mut shoots = |i: &u32| {
        let outcome = step(&mut scripts, "pistol", state, &held(*i));
        outcome
            .messages
            .iter()
            .any(|message| message.name == "shot")
    };
    (0..steps).filter(|i| shoots(i)).collect()
}

#[test]
fn the_pistol_of_the_guide_shoots_and_loads() {
    let mut pistol = scripts(&[("pistol", &from_guide(1))]);
    let mut state = pistol.start("pistol", 100, 0).unwrap();
    let left =
        |state: &ItemState| ["magazine", "spare"].map(|n| value(&pistol, "pistol", state, n));

    // Holding the key shoots once, and pressing it too early not at all.
    assert_eq!(shots(&mut state, 100, |_| vec!["fire"]), [0]);
    assert_eq!(left(&state), [16.0, 34.0]);
    let every_ten = |i| if i % 10 == 9 { vec!["fire"] } else { vec![] };
    assert_eq!(shots(&mut state, 60, every_ten), [9, 29, 49]);
    assert_eq!(left(&state), [13.0, 34.0]);

    // It points down for one and a half seconds.
    let load = |i| if i == 0 { vec!["reload"] } else { every_ten(i) };
    assert!(shots(&mut state, 90, load).is_empty());
    assert_eq!(state.tilt.up, -25.0);
    assert_eq!(left(&state), [13.0, 34.0]);
    shots(&mut state, 1, |_| vec![]);
    assert_eq!((state.tilt, left(&state)), (Turn::default(), [17.0, 30.0]));

    // By itself when it is empty, until nothing is left.
    let every_twenty = |i| if i % 20 == 0 { vec!["fire"] } else { vec![] };
    assert_eq!(shots(&mut state, 3000, every_twenty).len(), 47);
    assert_eq!(left(&state), [0.0, 0.0]);
    let empty = step(&mut pistol, "pistol", &mut state, &["fire"]);
    assert_eq!(empty.sounds[0].name, "empty");
    assert!(empty.messages.is_empty() && empty.kick.is_none());
}

#[test]
fn running_commands_again_gives_the_same() {
    let sources = [from_guide(0), from_guide(1)];
    let sources = [("torch", &*sources[0]), ("pistol", &*sources[1])];
    let (mut server, mut client) = (scripts(&sources), scripts(&sources));
    // Keys that go up and down without a pattern, hands that are busy now and then, and
    // commands that come late or in bunches.
    let mut seed = 7_u32;
    let mut random = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 16
    };
    let mut tick = u32::MAX - 500;
    let inputs: Vec<Input> = (0..3000)
        .map(|i| {
            tick = tick.wrapping_add([1, 1, 1, 0, 2, 12][random() as usize % 6]);
            Input {
                tick,
                held: (random() & random()) as u16 & keys(&["light", "fire", "reload"]),
                hands_free: i % 400 > 50,
            }
        })
        .collect();
    for item in ["torch", "pistol"] {
        let mut state = server.start(item, inputs[0].tick, 0).unwrap();
        let mut expected = Vec::new();
        for input in &inputs {
            let before = state;
            let outcome = server.step(item, &mut state, *input);
            expected.push((before, outcome, state));
        }
        let messages = expected
            .iter()
            .map(|(_, outcome, _)| outcome.messages.len());
        assert!(messages.sum::<usize>() > 20);
        // The client goes back to a state of the server for each snapshot.
        for from in (0..inputs.len() - 60).step_by(7) {
            let mut state = expected[from].0;
            for (input, (_, outcome, after)) in
                inputs[from..].iter().zip(&expected[from..]).take(60)
            {
                assert_eq!(client.step(item, &mut state, *input), *outcome);
                assert_eq!(state, *after);
            }
        }
    }
}
