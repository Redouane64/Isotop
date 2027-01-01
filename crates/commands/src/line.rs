// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What someone types: a command and its inputs, such as `set volume 0.5`.
//!
//! Inputs follow in their order, or with their names, as in `value=0.5 name=volume`. Double
//! quotes keep a text with spaces together, and `\` takes the next character as it is there.

use serde_json::{Map, Value};

use crate::{CommandInfo, Commands, read_value};

#[derive(Debug, PartialEq)]
pub struct Word {
    /// Where it starts in the line, in bytes.
    pub start: usize,
    pub text: String,
    /// Before the first quote, for names of inputs.
    plain: usize,
}

pub fn words(line: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut word: Option<Word> = None;
    let mut is_quoted = false;
    let mut chars = line.char_indices();
    while let Some((start, c)) = chars.next() {
        if c.is_whitespace() && !is_quoted {
            words.extend(word.take());
            continue;
        }
        let word = word.get_or_insert_with(|| Word {
            start,
            text: String::new(),
            plain: usize::MAX,
        });
        match c {
            '"' => {
                is_quoted = !is_quoted;
                word.plain = word.plain.min(word.text.len());
            }
            '\\' if is_quoted => word.text.extend(chars.next().map(|(_, c)| c)),
            _ => word.text.push(c),
        }
    }
    words.extend(word);
    words
}

/// As it has to be typed.
pub fn quoted(text: &str) -> String {
    let is_plain = !text.is_empty() && !text.contains(|c: char| c.is_whitespace() || c == '"');
    match is_plain {
        true => text.into(),
        false => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
    }
}

/// The inputs of a command in the order in which people give them: first those that it
/// can't do without.
pub fn inputs(info: &CommandInfo) -> Vec<(&str, &Value)> {
    let schema = &info.input_schema;
    let required = schema["required"].as_array();
    let is_required = |name: &str| required.is_some_and(|all| all.iter().any(|one| one == name));
    let all = schema["properties"].as_object().into_iter().flatten();
    let mut all: Vec<_> = all.map(|(name, schema)| (&**name, schema)).collect();
    all.sort_by_key(|(name, _)| !is_required(name));
    all
}

/// Such as `set NAME VALUE`. What can be left out is in brackets.
pub fn usage(info: &CommandInfo) -> String {
    let required = info.input_schema["required"].as_array();
    let mut text = info.name.clone();
    for (name, _) in inputs(info) {
        let shown = name.to_uppercase();
        let is_required = required.is_some_and(|all| all.iter().any(|one| one == name));
        text += &match is_required {
            true => format!(" {shown}"),
            false => format!(" [{shown}]"),
        };
    }
    text
}

pub fn help(info: &CommandInfo) -> String {
    let mut text = format!("{}\n{}", usage(info), info.description);
    for (name, schema) in inputs(info) {
        let about = schema["description"].as_str().unwrap_or_default();
        text += &format!("\n  {}: {about}", name.to_uppercase());
        let choices = options(schema);
        if !choices.is_empty() {
            text += &format!(" ({})", choices.join(", "));
        }
    }
    text
}

/// One line for each command.
pub fn help_all<'a>(commands: impl IntoIterator<Item = &'a CommandInfo>) -> String {
    let commands = commands.into_iter();
    let lines = commands.map(|info| format!("{}: {}", usage(info), info.description));
    lines.collect::<Vec<_>>().join("\n")
}

pub fn unknown(name: &str) -> String {
    let name: String = name.chars().take(60).collect();
    format!("there is no command {name:?}; help lists them")
}

/// The command of a line and its input, or what is wrong with it.
pub fn parse<'a>(commands: &'a Commands, line: &str) -> Result<(&'a CommandInfo, Value), String> {
    read(commands, line, false)
}

/// The same, but if the last input is a text, it gets all words that are left.
pub fn parse_sentence<'a>(
    commands: &'a Commands,
    line: &str,
) -> Result<(&'a CommandInfo, Value), String> {
    read(commands, line, true)
}

fn read<'a>(
    commands: &'a Commands,
    line: &str,
    is_sentence: bool,
) -> Result<(&'a CommandInfo, Value), String> {
    let mut words = words(line).into_iter();
    let name = words.next().map(|word| word.text).unwrap_or_default();
    let info = commands.get(&name).ok_or_else(|| unknown(&name))?;
    let inputs = inputs(info);
    let mut given = Map::new();
    for word in words {
        let (input, text) = match named(&word, &inputs) {
            Some(named) => named,
            None => {
                let mut left = inputs.iter().filter(|(name, _)| !given.contains_key(*name));
                let Some(next) = left.next() else {
                    let last = inputs.last().and_then(|(name, _)| given.get_mut(*name));
                    let Some(Value::String(text)) = last.filter(|_| is_sentence) else {
                        return Err(format!("too much; it is: {}", usage(info)));
                    };
                    *text += " ";
                    *text += &word.text;
                    continue;
                };
                (*next, &*word.text)
            }
        };
        let (name, schema) = input;
        let value = read_value(schema, text.into());
        if given.insert(name.into(), value).is_some() {
            return Err(format!("{name} is there twice"));
        }
    }
    let required = info.input_schema["required"].as_array();
    let required = required.into_iter().flatten().filter_map(Value::as_str);
    if let Some(missing) = required.into_iter().find(|name| !given.contains_key(*name)) {
        return Err(format!(
            "{} is missing; it is: {}",
            missing.to_uppercase(),
            usage(info)
        ));
    }
    Ok((info, Value::Object(given)))
}

/// The input and its text, for a word such as `name=volume`.
fn named<'a, 'b>(
    word: &'b Word,
    inputs: &[(&'a str, &'a Value)],
) -> Option<((&'a str, &'a Value), &'b str)> {
    let (name, text) = word.text.split_once('=')?;
    let input = inputs.iter().find(|(known, _)| *known == name)?;
    (name.len() < word.plain).then_some((*input, text))
}

/// The values of an input that has only some.
pub fn options(schema: &Value) -> Vec<String> {
    let kinds = ["enum", "oneOf", "anyOf"].map(|keyword| schema[keyword].as_array());
    let kinds = kinds.into_iter().flatten().flatten();
    let texts = kinds.filter_map(|kind| kind.as_str().or(kind["const"].as_str()));
    texts.map(Into::into).collect()
}
