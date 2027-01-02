// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reads and changes any value of a line, whatever its statement is.

use crate::edit::{Written, can_have_spaces, edited, quoted, replaced, split, written};
use crate::models::{check_animation_name, check_model_name};
use crate::statements::listed;
use crate::{Setting, Words, check_name, kind, shapes, with_property, without_comment};
use map_api::{MAX_FACES, MAX_VALUE};
use world::{Meaning, Property, Value};

/// What a single side of a shape has of its own, as the line says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    /// Such as `+x`, `slope` or `0.7,0,0.7`.
    pub name: String,
    pub texture: Option<String>,
    pub tile: Option<String>,
    pub shift: Option<String>,
}

/// What a side can have, and the word for it in a line.
const OF_SIDES: [(&str, &str); 3] = [
    ("texture", "on"),
    ("tile", "tile-on"),
    ("shift", "shift-on"),
];

/// What the line says for this value of its statement or property of its entity. The
/// last one counts. Several words have one space between them, and a flag is `true`.
/// None if the line doesn't say it, or something after it replaces it. A size before a
/// `fit` is still there, because it counts again without the `fit`.
pub fn read_value(line: &str, name: &str) -> Option<String> {
    if kind(line) == Some("entity") {
        return property(line, name);
    }
    let (known, all) = written(line).ok()?;
    let setting = known.value(name)?;
    let mut counting = all.iter().zip(counting(&all));
    let (last, _) = counting.rfind(|(value, counts)| *counts && value.name == name)?;
    match setting.property.default {
        Value::Bool(_) => Some("true".into()),
        _ if can_have_spaces(name) => Words(&line[last.values[0].clone()]).text(name).ok(),
        _ => Some(joined(line, last, 0)),
    }
}

/// Gives a value of the line's statement or a property of its entity another value, or
/// takes it out. A new one comes last, before the comment. What it replaces, such as
/// `fit` when there is a new `tile`, goes. The rest of the line stays as it is.
///
/// Whether the values fit together, such as `min` and `max`, only the parser says.
pub fn with_value(line: &str, name: &str, value: Option<&str>) -> Result<String, String> {
    if kind(line) == Some("entity") {
        check_name("a property", name)?;
        value.map_or(Ok(()), |value| check_text(name, value))?;
        return with_property(line, name, value);
    }
    let (known, all) = written(line)?;
    if known.value(name).is_none() && known.words(name).is_some() {
        return Err(format!(
            "{name} can be there several times, so it is no single value"
        ));
    }
    let setting = known.value(name);
    let setting = setting.ok_or_else(|| known.unknown(name).message)?;
    let new = words(setting, value)?;
    if new.is_none() {
        let has = |name| all.iter().any(|value| value.name == name);
        let is_only_slope =
            SLOPES.contains(&name) && has(name) && !SLOPES.iter().all(|slope| has(slope));
        if setting.is_required || is_only_slope {
            return Err(known.needs(name));
        }
    }
    // What had no effect goes too, or it would have one again without what replaced it.
    let gone = all.iter().zip(counting(&all)).filter(|(value, counts)| {
        let is_dead = !counts && are_related(name, value.name);
        let is_other_slope =
            name != value.name && [name, value.name].iter().all(|name| SLOPES.contains(name));
        is_dead || new.is_some() && (replaces(name, value.name) || is_other_slope)
    });
    let line = replaced(line, gone.map(|(value, _)| (value.whole.clone(), "")));
    let new: Option<Vec<&str>> = new
        .as_ref()
        .map(|new| new.iter().map(String::as_str).collect());
    let changed = edited(&line, &written(&line)?.1, name, new.as_deref());
    // A quote inside of a word can turn what comes after it into something else.
    let is_there = |all: &[Written]| all.iter().any(|value| value.name == name);
    match written(&changed) {
        Ok((_, all)) if is_there(&all) == new.is_some() => Ok(changed),
        _ => Err(format!(
            "{name} can't be changed here, because a word of this line has a quote in it"
        )),
    }
}

/// What each side of the line's shape has of its own, in the order of the line.
pub fn sides(line: &str) -> Vec<Side> {
    let mut sides: Vec<Side> = Vec::new();
    let Ok((_, all)) = written(line) else {
        return sides;
    };
    for value in &all {
        let Some((what, _)) = OF_SIDES.iter().find(|(_, word)| *word == value.name) else {
            continue;
        };
        let name = &line[value.values[0].clone()];
        let at = sides.iter().position(|side| side.name == name);
        let at = at.unwrap_or(sides.len());
        if at == sides.len() {
            if at == MAX_FACES {
                break;
            }
            sides.push(Side {
                name: name.into(),
                ..Side::default()
            });
        }
        let new = Some(joined(line, value, 1));
        match *what {
            "texture" => sides[at].texture = new,
            "tile" => sides[at].tile = new,
            _ => sides[at].shift = new,
        }
    }
    sides
}

/// Gives one side of the line's shape a `texture`, `tile` or `shift` of its own, or takes
/// it out. Whether the shape has this side, only the parser says.
pub fn with_side(
    line: &str,
    side: &str,
    what: &str,
    value: Option<&str>,
) -> Result<String, String> {
    let word = OF_SIDES.iter().find(|(name, _)| *name == what);
    let (_, word) = word.ok_or("a side has only a texture, tile and shift")?;
    let (known, all) = written(line)?;
    let setting = known.value(what).filter(|_| known.words(word).is_some());
    let setting = setting.ok_or_else(|| known.unknown(word).message)?;
    let mut rest = Words(side);
    shapes::side_name(known, &mut rest, word).map_err(|mistake| mistake.message)?;
    if side.contains(char::is_whitespace) || side.contains(['#', '"']) {
        return Err(format!("a side is a single word, not {side:?}"));
    }
    // To give or take, as for the whole shape.
    let new = match value {
        Some(_) => words(setting, value)?,
        None => None,
    };
    let same: Vec<Written> = all
        .into_iter()
        .filter(|value| value.name == *word && line[value.values[0].clone()] == *side)
        .collect();
    let new: Option<Vec<&str>> = new.as_ref().map(|new| {
        [side]
            .into_iter()
            .chain(new.iter().map(String::as_str))
            .collect()
    });
    Ok(edited(line, &same, word, new.as_deref()))
}

/// The words of a value from number `from` on.
fn joined(line: &str, value: &Written, from: usize) -> String {
    let words = value.values[from..].iter().map(|at| &line[at.clone()]);
    words.collect::<Vec<_>>().join(" ")
}

/// Values of which a later one can replace an earlier one: how the texture lies, and
/// whether light shows a curve as round.
const RELATED: [&[&str]; 2] = [&["tile", "tile-v", "wrap", "fit"], &["smooth", "sharp"]];
/// A wedge can't have both.
const SLOPES: [&str; 2] = ["rises", "drops"];

fn are_related(a: &str, b: &str) -> bool {
    RELATED
        .iter()
        .any(|names| names.contains(&a) && names.contains(&b))
}

/// Whether a value has no effect if this other one comes after it. A `tile` before a
/// `fit` only waits until the `fit` is gone.
fn replaces(later: &str, earlier: &str) -> bool {
    match earlier {
        "fit" | "smooth" | "sharp" => later != earlier && are_related(later, earlier),
        _ => false,
    }
}

/// Which of the values have an effect, or would have one without a `fit` that has one.
fn counting(all: &[Written]) -> Vec<bool> {
    let mut later: Vec<&str> = Vec::new();
    let mut has_dead_fit = false;
    let counts = all.iter().rev().map(|&Written { name, .. }| {
        let is_replaced = later.iter().any(|later| replaces(later, name));
        // The parser forgets these at each `fit`.
        let is_forgotten = has_dead_fit && ["tile-v", "wrap"].contains(&name);
        has_dead_fit |= is_replaced && name == "fit";
        if !later.contains(&name) {
            later.push(name);
        }
        !is_replaced && !is_forgotten
    });
    let mut counts: Vec<bool> = counts.collect();
    counts.reverse();
    counts
}

/// A new value as a line writes it. None to take it out.
fn words(setting: &Setting, value: Option<&str>) -> Result<Option<Vec<String>>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let name = setting.property.name.as_str();
    match setting.property.default {
        Value::Bool(_) => {
            return match value {
                "true" => Ok(Some(Vec::new())),
                "false" => Ok(None),
                _ => Err(format!("{name} must be true or false, not {value:?}")),
            };
        }
        // Nothing to name.
        Value::Text(_) if value.is_empty() && !setting.is_required => return Ok(None),
        _ => {}
    }
    if can_have_spaces(name) {
        check_text(name, value)?;
        if name == "animation" {
            check_animation_name(value)?;
        }
        return Ok(Some(vec![quoted(value)]));
    }
    let words = split(name, value, setting.words)?;
    let allows = &setting.property.allows;
    if allows.meaning == Some(Meaning::Material) {
        check_name("a texture", words[0])?;
    } else if name == "path" || allows.meaning == Some(Meaning::Path) {
        check_name("a path", words[0])?;
    } else if allows.meaning == Some(Meaning::Model) {
        check_model_name(words[0]).map_err(|mistake| mistake.message)?;
    } else if !allows.choices.is_empty() {
        let mut choices = allows.choices.iter().map(|choice| choice.name.as_str());
        if !choices.any(|choice| choice == words[0]) {
            let choices: Vec<_> = allows.choices.iter().map(|c| c.name.as_str()).collect();
            let choices = listed(&choices, "or");
            return Err(format!("{name} must be {choices}, not {:?}", words[0]));
        }
    } else {
        for word in &words {
            check_number(setting, word)?;
        }
    }
    Ok(Some(words.into_iter().map(String::from).collect()))
}

/// As the parser reads it.
fn check_number(setting: &Setting, word: &str) -> Result<(), String> {
    let Property { name, allows, .. } = &setting.property;
    if setting.is_whole {
        let number = word.parse::<u64>();
        let number = number.map_err(|_| format!("{name} must be a whole number, not {word:?}"))?;
        return match allows.min.zip(allows.max) {
            Some((min, max)) if !(min..=max).contains(&(number as f64)) => {
                Err(format!("{name} must be from {min} to {max}, not {word}"))
            }
            _ => Ok(()),
        };
    }
    let number = word.parse::<f32>();
    let number = number.map_err(|_| format!("{name} must be a number, not {word:?}"))?;
    if !number.is_finite() {
        return Err(format!("{name} must be a finite number, not {word}"));
    }
    let limits = (allows.min.zip(allows.max)).map(|(min, max)| (min as f32, max as f32));
    match limits {
        Some((min, max)) if !(min..=max).contains(&number) => {
            Err(format!("{name} must be from {min} to {max}, not {word}"))
        }
        _ => Ok(()),
    }
}

/// Any text, as long as it stays in its line.
fn check_text(name: &str, value: &str) -> Result<(), String> {
    if value.len() > MAX_VALUE {
        return Err(format!("the value of {name} is too long"));
    }
    if value.contains(['\n', '\r']) {
        return Err(format!("the value of {name} must be in one line"));
    }
    Ok(())
}

/// Of an entity.
fn property(line: &str, name: &str) -> Option<String> {
    let mut words = Words(without_comment(line));
    words.next()?;
    words.next()?;
    let mut last = None;
    while let Some(found) = words.next() {
        let value = words.text(found).ok()?;
        if found == name {
            last = Some(value);
        }
    }
    last
}
