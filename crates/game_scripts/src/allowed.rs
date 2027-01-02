// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts say about their type and its properties for whoever makes a map: which
//! values are allowed, what they stand for, and the icon.

use crate::functions::{List, short, unexpected};
use script_api::{Kind, Parameter, Value};
use world::{Choice, Meaning};

const MAX_CHOICES: usize = 64;
/// Bytes of a choice or an icon.
const MAX_NAME: usize = 64;
/// Bytes.
const MAX_UNIT: usize = 16;

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let property = || {
        let what = "The name of one that `property` has added";
        input("property", Kind::Text, what)
    };
    list.while_loading(
        "choices",
        "Says which texts a property can have, so that people choose one from a list. A map with \
         another text gets a warning.",
        vec![
            property(),
            input("names", Kind::Text, "All of them, separated by spaces"),
            input(
                "descriptions",
                Kind::List(&Kind::Text),
                "What each of them means, in the same order",
            )
            .optional(),
        ],
        |definition, inputs| match inputs {
            [Value::Text(property), Value::Text(names), about] => {
                let choices = choices(names, about)?;
                definition.allow(property, |allows| allows.choices = choices)
            }
            _ => unexpected(),
        },
    );
    list.while_loading(
        "range",
        "Says which numbers make sense for a property, or for each part of a vector. A map can \
         still have others, so the script has to cope with them.",
        vec![
            property(),
            input("low", Kind::Number, "The smallest. Any unless given").optional(),
            input("high", Kind::Number, "The largest. Any unless given").optional(),
        ],
        |definition, inputs| {
            let [Value::Text(property), low, high] = inputs else {
                return unexpected();
            };
            let (low, high) = (number(low), number(high));
            if let (Some(low), Some(high)) = (low, high)
                && low > high
            {
                return Err("`low` can't be above `high`".into());
            }
            definition.allow(property, |allows| (allows.min, allows.max) = (low, high))
        },
    );
    list.while_loading(
        "unit",
        "Says what the numbers of a property count, and by how much they usually change.",
        vec![
            property(),
            input(
                "unit",
                Kind::Text,
                "Such as `m`, `m/s`, `s` or `degrees`, up to 16 bytes",
            ),
            input("step", Kind::Number, "More than 0. 1 unless given").optional(),
        ],
        |definition, inputs| {
            let [Value::Text(property), Value::Text(unit), step] = inputs else {
                return unexpected();
            };
            if unit.is_empty() || unit.len() > MAX_UNIT || unit.contains(char::is_control) {
                return Err(format!(
                    "a unit needs a text of up to {MAX_UNIT} bytes, such as `m/s`"
                ));
            }
            let step = number(step).or(Some(1.0));
            definition.allow(property, |allows| {
                (allows.unit, allows.step) = (Some(unit.clone()), step);
            })
        },
    );
    list.while_loading(
        "means",
        "Says what a property stands for, so that people can choose it in a better way than by \
         writing it.",
        vec![
            property(),
            input(
                "meaning",
                Kind::Text,
                "For a text: `material`, `sound`, `music`, `model`, `path` for a path of \
                 the map, or `action` for an action of the game's own, by its name in the \
                 controls. For a vector: `color` with \
                 red, green and blue from 0 to 255, `place` for one in the map, or `way` for one from the \
                 entity to somewhere else. For a number: `facing`, a direction in degrees",
            ),
        ],
        |definition, inputs| {
            let [Value::Text(property), Value::Text(name)] = inputs else {
                return unexpected();
            };
            let meaning = Meaning::ALL.into_iter().find(|m| m.name() == name);
            let meaning = meaning.ok_or_else(|| {
                let names = Meaning::ALL.map(|meaning| format!("`{}`", meaning.name()));
                format!("`meaning` must be one of {}", names.join(", "))
            })?;
            definition.allow(property, |allows| allows.meaning = Some(meaning))
        },
    );
    list.while_loading(
        "icon",
        "Chooses the icon of this type in the editor. One that the editor doesn't know changes \
         nothing.",
        vec![input("name", Kind::Text, "Such as `lightbulb`")],
        |definition, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
            if name.is_empty() || name.len() > MAX_NAME || !name.chars().all(valid) {
                return Err(format!(
                    "an icon needs small letters, digits, `-` and `_`, at most {MAX_NAME}"
                ));
            }
            definition.change(|t| t.with_icon(name))
        },
    );
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => Some(*number),
        _ => None,
    }
}

fn choices(names: &str, descriptions: &Value) -> Result<Vec<Choice>, String> {
    let names: Vec<&str> = names.split_whitespace().take(MAX_CHOICES + 1).collect();
    if names.is_empty() || names.len() > MAX_CHOICES {
        return Err(format!("`names` needs 1 to {MAX_CHOICES} names"));
    }
    for (i, name) in names.iter().enumerate() {
        if name.len() > MAX_NAME {
            return Err(format!("a choice can have {MAX_NAME} bytes"));
        }
        if names[..i].contains(name) {
            return Err(format!("the choice `{name}` is there twice"));
        }
    }
    let descriptions = match descriptions {
        Value::List(texts) if texts.len() != names.len() => {
            let (wanted, given) = (names.len(), texts.len());
            return Err(format!(
                "`descriptions` needs one text for each choice: {wanted}, not {given}"
            ));
        }
        Value::List(texts) => texts.iter().map(described).collect::<Result<_, _>>()?,
        _ => vec![String::new(); names.len()],
    };
    let choices = names.into_iter().zip(descriptions);
    let choice = |(name, description): (&str, String)| Choice {
        name: name.into(),
        description,
    };
    Ok(choices.map(choice).collect())
}

fn described(text: &Value) -> Result<String, String> {
    let Value::Text(text) = text else {
        return unexpected();
    };
    short(text)?;
    Ok(text.clone())
}
