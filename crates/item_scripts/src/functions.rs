// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What item scripts can call.

use crate::{Act, ItemSound, ItemState, Kick, MAX_ACTIONS, MAX_VALUES, Message, Outcome, Turn};
use script_api::{Function, Functions, Kind, Parameter, Value};
use std::ops::RangeInclusive;
use std::sync::Arc;
use world::{Sound, is_name};

/// In one call.
const MAX_SOUNDS: usize = 4;
const MAX_MESSAGES: usize = 8;
/// Bytes of the name of a state, a message or an action of the player.
pub const MAX_NAME: usize = 32;
/// Bytes of a text in a message.
const MAX_TEXT: usize = 64;
const USUAL_DISTANCE: f32 = 22.0;
/// In degrees.
const TURNS: RangeInclusive<f32> = -90.0..=90.0;
const KICK_SECONDS: RangeInclusive<f32> = 0.0..=2.0;

/// The states that a script has, and what they are at the start.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Defined {
    pub names: Vec<String>,
    pub values: [f32; MAX_VALUES],
}

/// What the functions work on.
#[derive(Default)]
pub struct Host {
    actions: Vec<String>,
    /// Only while a script is loaded.
    pub(crate) loading: Option<Defined>,
    /// Of the script that runs.
    defined: Arc<Defined>,
    /// As the script leaves it, except for what is held, which is from the command before.
    pub(crate) state: ItemState,
    /// Held in this command.
    held: u16,
    pub(crate) outcome: Outcome,
}

impl Host {
    pub(crate) fn new(actions: &[String]) -> Self {
        let mut new = Self::default();
        new.set_actions(actions);
        new
    }

    pub(crate) fn set_actions(&mut self, names: &[String]) {
        self.actions = names.iter().take(MAX_ACTIONS).cloned().collect();
    }

    pub(crate) fn begin_call(&mut self, state: ItemState, held: u16, defined: &Arc<Defined>) {
        self.state = state;
        self.held = held;
        self.defined = Arc::clone(defined);
        self.outcome = Outcome::default();
    }

    fn define(&mut self, name: &str, value: f32) -> Result<(), String> {
        let Some(defined) = &mut self.loading else {
            return Err("this only works outside functions".into());
        };
        check_name("state", name)?;
        if defined.names.iter().any(|other| other == name) {
            return Err(format!("there already is a state `{name}`"));
        }
        let Some(place) = defined.values.get_mut(defined.names.len()) else {
            return Err(format!("a script can have {MAX_VALUES} states"));
        };
        *place = value;
        defined.names.push(name.into());
        Ok(())
    }

    fn value(&mut self, name: &str) -> Result<&mut f32, String> {
        let names = &self.defined.names;
        match names.iter().position(|other| other == name) {
            Some(place) => Ok(&mut self.state.values[place]),
            None => Err(unknown("state of this script", name, names)),
        }
    }

    /// The bit of an action.
    fn action(&self, name: &str) -> Result<u16, String> {
        match self.actions.iter().position(|other| other == name) {
            Some(place) => Ok(1 << place),
            None => Err(unknown("action of this project", name, &self.actions)),
        }
    }
}

type Results = Result<Vec<Value>, String>;

/// Everything that an item script can call.
pub fn functions() -> Functions<Host> {
    let mut list = List(Functions::default());
    remember(&mut list);
    ask(&mut list);
    show(&mut list);
    list.0
}

struct List(Functions<Host>);

impl List {
    /// Adds one that only works while the script runs for a command.
    fn add(
        &mut self,
        name: &'static str,
        description: &'static str,
        inputs: Vec<Parameter>,
        results: Vec<Parameter>,
        logic: impl Fn(&mut Host, &[Value]) -> Results + Send + Sync + 'static,
    ) {
        self.add_anywhere(
            name,
            description,
            inputs,
            results,
            move |host, inputs| match host.loading {
                Some(_) => Err("this only works in a function that the engine calls".into()),
                None => logic(host, inputs),
            },
        );
    }

    fn add_anywhere(
        &mut self,
        name: &'static str,
        description: &'static str,
        inputs: Vec<Parameter>,
        results: Vec<Parameter>,
        logic: impl Fn(&mut Host, &[Value]) -> Results + Send + Sync + 'static,
    ) {
        let function = Function {
            name,
            description,
            inputs,
            results,
        };
        let added = self.0.register(function, logic);
        added.expect("the functions of the engine are described well");
    }
}

/// What the engine keeps for the script.
fn remember(list: &mut List) {
    let input = Parameter::new;
    list.add_anywhere(
        "state",
        "Declares a number that the engine keeps for each player who holds the item. Only works \
         outside functions, at most 8 times.",
        vec![
            input(
                "name",
                Kind::Text,
                "Small letters, digits, `-` and `_`, at most 32",
            ),
            input(
                "value",
                Kind::Number,
                "What it is when a player takes the item",
            ),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(name), Value::Number(value)] = inputs else {
                return unexpected();
            };
            host.define(name, small("value", *value)?)?;
            Ok(vec![])
        },
    );
    list.add(
        "get",
        "Reads a number that `state` has declared.",
        vec![input("name", Kind::Text, "As in `state`")],
        vec![input("value", Kind::Number, "With about 7 digits")],
        |host, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            Ok(vec![Value::Number((*host.value(name)?).into())])
        },
    );
    list.add(
        "set",
        "Changes a number that `state` has declared.",
        vec![
            input("name", Kind::Text, "As in `state`"),
            input("value", Kind::Number, "About 7 digits are kept"),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(name), Value::Number(value)] = inputs else {
                return unexpected();
            };
            *host.value(name)? = small("value", *value)?;
            Ok(vec![])
        },
    );
}

/// What the player does.
fn ask(list: &mut List) {
    let action = || Parameter::new("action", Kind::Text, "One of the actions of the project");
    list.add(
        "held",
        "Tells whether the player holds the key of an action. Never while they carry something \
         else, and then not until they let go of the key.",
        vec![action()],
        vec![Parameter::new("held", Kind::Bool, "Whether it is held")],
        |host, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            Ok(vec![Value::Bool(host.held & host.action(name)? != 0)])
        },
    );
    list.add(
        "pressed",
        "Tells whether the player has just begun to hold the key of an action. A key that was \
         held before they took the item doesn't count.",
        vec![action()],
        vec![Parameter::new(
            "pressed",
            Kind::Bool,
            "Only true in the first step of each press",
        )],
        |host, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let new = host.held & !host.state.held;
            Ok(vec![Value::Bool(new & host.action(name)? != 0)])
        },
    );
}

/// What players notice, and other scripts.
fn show(list: &mut List) {
    let input = Parameter::new;
    let up = || input("up", Kind::Number, "Degrees, from -90 to 90");
    let left = || input("left", Kind::Number, "Degrees, from -90 to 90");
    list.add(
        "play_sound",
        "Plays a sound where the player is, for everyone near. A script can play 4 in a step.",
        vec![
            input(
                "sound",
                Kind::Text,
                "`click` for the file `sounds/click.wav`. Without the file there is silence",
            ),
            input(
                "distance",
                Kind::Number,
                "How many metres away it becomes silent, from 0.1 to 1000. 22 unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(name), distance] = inputs else {
                return unexpected();
            };
            check_name("sound", name)?;
            let distance = number("distance", distance, USUAL_DISTANCE, 0.1..=Sound::MAX_RANGE)?;
            if host.outcome.sounds.len() == MAX_SOUNDS {
                return Err(format!("a script can play {MAX_SOUNDS} sounds in a step"));
            }
            host.outcome.sounds.push(ItemSound {
                name: name.clone(),
                distance,
            });
            Ok(vec![])
        },
    );
    list.add(
        "act",
        "Lets the player do something that others see, such as waving, on top of how they move. \
         It replaces the last one.",
        vec![
            input(
                "action",
                Kind::Text,
                "One of the actions beside the player's model, not a key. Left out, the last one \
                 ends early",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            host.outcome.act = Some(match inputs {
                [Value::Nothing] => Act::End,
                [Value::Text(name)] => {
                    check_name("action", name)?;
                    Act::Begin(name.clone())
                }
                _ => return unexpected(),
            });
            Ok(vec![])
        },
    );
    list.add(
        "kick",
        "Turns the item in the player's own view for a moment. It changes neither the aim nor \
         what others see.",
        vec![
            up(),
            left(),
            input("seconds", Kind::Number, "Until it is back, from 0 to 2"),
        ],
        vec![],
        |host, inputs| {
            let [up, left, seconds] = inputs else {
                return unexpected();
            };
            host.outcome.kick = Some(Kick {
                turn: turn(up, left)?,
                seconds: number("seconds", seconds, 0.0, KICK_SECONDS)?,
            });
            Ok(vec![])
        },
    );
    list.add(
        "tilt",
        "Turns the item in the player's own view, until the script turns it again. \
         `tilt(0, 0)` holds it as usual.",
        vec![up(), left()],
        vec![],
        |host, inputs| {
            let [up, left] = inputs else {
                return unexpected();
            };
            host.state.tilt = turn(up, left)?;
            Ok(vec![])
        },
    );

    let what = "Left out, or a number, a vector, yes or no, or a text of at most 64 bytes";
    let value = |name| input(name, Kind::Any, what).optional();
    list.add(
        "tell",
        "Sends a message to the scripts on the server, which decide what happens in the world. \
         Those that have a function `told` get the message, the player and the values. A script \
         can send 8 in a step.",
        vec![
            input(
                "message",
                Kind::Text,
                "A name: small letters, digits, `-` and `_`, at most 32",
            ),
            value("a"),
            value("b"),
            value("c"),
            value("d"),
            value("e"),
            value("f"),
            value("g"),
            value("h"),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(name), values @ ..] = inputs else {
                return unexpected();
            };
            check_name("message", name)?;
            for value in values {
                match value {
                    Value::Text(text) if text.len() > MAX_TEXT => {
                        return Err(format!("a text in a message can have {MAX_TEXT} bytes"));
                    }
                    Value::List(_) | Value::Entity(_) | Value::Player(_) => {
                        return Err("a message takes numbers, vectors, yes or no, and texts".into());
                    }
                    _ => {}
                }
            }
            if host.outcome.messages.len() == MAX_MESSAGES {
                return Err(format!(
                    "a script can send {MAX_MESSAGES} messages in a step"
                ));
            }
            let count = values.iter().rposition(|value| *value != Value::Nothing);
            let values = &values[..count.map_or(0, |last| last + 1)];
            host.outcome.messages.push(Message {
                name: name.clone(),
                values: values.to_vec(),
            });
            Ok(vec![])
        },
    );
}

fn check_name(what: &str, name: &str) -> Result<(), String> {
    match is_name(name, MAX_NAME) {
        true => Ok(()),
        false => Err(format!(
            "the name of the {what} needs small letters, digits, `-` and `_`, at most {MAX_NAME}"
        )),
    }
}

fn unknown(what: &str, name: &str, known: &[String]) -> String {
    match known.is_empty() {
        true => format!("`{name}` is no {what}, which has none"),
        false => format!("`{name}` is no {what}. There are: {}", known.join(", ")),
    }
}

/// As the engine keeps it.
fn small(name: &str, value: f64) -> Result<f32, String> {
    let value = value as f32;
    match value.is_finite() {
        true => Ok(value),
        false => Err(format!("`{name}` is too large")),
    }
}

fn turn(up: &Value, left: &Value) -> Result<Turn, String> {
    Ok(Turn {
        up: number("up", up, 0.0, TURNS)?,
        left: number("left", left, 0.0, TURNS)?,
    })
}

fn number(
    name: &str,
    value: &Value,
    usual: f32,
    range: RangeInclusive<f32>,
) -> Result<f32, String> {
    let number = match value {
        Value::Number(number) => *number as f32,
        _ => usual,
    };
    match range.contains(&number) {
        true => Ok(number),
        false => {
            let (min, max) = range.into_inner();
            Err(format!("`{name}` must be from {min} to {max}"))
        }
    }
}

/// `script_api` has checked the inputs, so this only happens if a description
/// does not fit its logic.
fn unexpected<T>() -> Result<T, String> {
    Err("the engine got other inputs than it describes".into())
}
