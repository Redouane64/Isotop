// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What someone types: a command and its inputs, such as `set volume 0.5`.
//!
//! Inputs follow in their order, or with their names, as in `value=0.5 name=volume`. Double
//! quotes keep a text with spaces together, and `\` takes the next character as it is there.

use commands::{CommandInfo, Commands};
use serde_json::{Map, Value};

use crate::GameCommands;
use crate::game::Game;

/// Choices that the person sees at a time.
const MAX_CHOICES: usize = 200;

#[derive(Debug, PartialEq)]
struct Word {
    /// Where it starts in the line, in bytes.
    start: usize,
    text: String,
    /// Before the first quote, for names of inputs.
    plain: usize,
}

/// What can go in place of the last word.
#[derive(Debug, Default, PartialEq)]
pub struct Completion {
    /// Where that word starts, in bytes.
    pub start: usize,
    pub choices: Vec<String>,
}

fn words(line: &str) -> Vec<Word> {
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
fn quoted(text: &str) -> String {
    let is_plain = !text.is_empty() && !text.contains(|c: char| c.is_whitespace() || c == '"');
    match is_plain {
        true => text.into(),
        false => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
    }
}

/// The inputs of a command in the order in which people give them: first those that it
/// can't do without.
fn inputs(info: &CommandInfo) -> Vec<(&str, &Value)> {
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

pub fn unknown(name: &str) -> String {
    let name: String = name.chars().take(60).collect();
    format!("there is no command {name:?}; help lists them")
}

/// Whether the text has this in it, in small or capital letters.
pub fn contains(text: &str, search: &str) -> bool {
    search.is_empty() || text.to_lowercase().contains(&search.to_lowercase())
}

/// The command of a line and its input, or what is wrong with it.
pub fn parse<'a>(commands: &'a Commands, line: &str) -> Result<(&'a CommandInfo, Value), String> {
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
                let next = left.next();
                let next = next.ok_or_else(|| format!("too much; it is: {}", usage(info)))?;
                (*next, &*word.text)
            }
        };
        let (name, schema) = input;
        let value = commands::read_value(schema, text.into());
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
fn options(schema: &Value) -> Vec<String> {
    let kinds = ["enum", "oneOf", "anyOf"].map(|keyword| schema[keyword].as_array());
    let kinds = kinds.into_iter().flatten().flatten();
    let texts = kinds.filter_map(|kind| kind.as_str().or(kind["const"].as_str()));
    texts.map(Into::into).collect()
}

/// What the last word of the line can become.
pub fn complete(commands: &GameCommands, game: &Game, line: &str) -> Completion {
    let mut words = words(line);
    // After a space, a new one starts.
    let is_done = words.last().is_none_or(|last| {
        let has_space = line.ends_with(char::is_whitespace);
        // Inside quotes, a space belongs to the word.
        has_space && !last.text.ends_with(char::is_whitespace)
    });
    let last = match is_done {
        true => Word {
            start: line.len(),
            text: String::new(),
            plain: usize::MAX,
        },
        false => words.pop().expect("there is a last one"),
    };
    let names = || commands.names().map(String::from).collect();
    let all: Vec<String> = match &words[..] {
        [] => names(),
        [command, given @ ..] => {
            let Some(info) = commands.commands.get(&command.text) else {
                return Completion::default();
            };
            let Some((input, schema)) = inputs(info).into_iter().nth(given.len()) else {
                return Completion::default();
            };
            let given: Vec<&str> = given.iter().map(|word| &*word.text).collect();
            let options = options(schema);
            match (&*command.text, input) {
                ("help", "command") => names(),
                _ if options.is_empty() => commands.choices(game, &command.text, input, &given),
                _ => options,
            }
        }
    };
    // Whoever remembers only the middle of a name finds it too.
    let starts = all.iter().filter(|name| name.starts_with(&last.text));
    let mut choices: Vec<String> = starts.take(MAX_CHOICES).cloned().collect();
    if choices.is_empty() {
        let within = all.iter().filter(|name| contains(name, &last.text));
        choices = within.take(MAX_CHOICES).cloned().collect();
    }
    Completion {
        start: last.start,
        choices,
    }
}

impl Completion {
    /// Goes as far as all choices agree. Returns whether the line has changed.
    pub fn apply(&self, line: &mut String) -> bool {
        let Some(first) = self.choices.first() else {
            return false;
        };
        let new = match &self.choices[..] {
            [only] => format!("{} ", quoted(only)),
            [_, others @ ..] => {
                let shared = others.iter().fold(first.len(), |shared, other| {
                    let same = first.chars().zip(other.chars());
                    let same = same.take_while(|(a, b)| a == b);
                    shared.min(same.map(|(c, _)| c.len_utf8()).sum())
                });
                // Without the end quote, more can be typed.
                let shared = &first[..shared];
                match shared.contains(char::is_whitespace) {
                    true => format!("\"{shared}"),
                    false => shared.into(),
                }
            }
            [] => return false,
        };
        let old = &line[self.start..];
        if new.len() <= old.len() && self.choices.len() > 1 {
            return false;
        }
        let has_changed = new != old;
        line.replace_range(self.start.., &new);
        has_changed
    }
}
