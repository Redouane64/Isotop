// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Completes what someone types.

use commands::line::{inputs, options, quoted, words};

use crate::GameCommands;
use crate::game::Game;

/// Choices that the person sees at a time.
const MAX_CHOICES: usize = 200;

/// What can go in place of the last word.
#[derive(Debug, Default, PartialEq)]
pub struct Completion {
    /// Where that word starts, in bytes.
    pub start: usize,
    pub choices: Vec<String>,
}

/// Whether the text has this in it, in small or capital letters.
pub fn contains(text: &str, search: &str) -> bool {
    search.is_empty() || text.to_lowercase().contains(&search.to_lowercase())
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
    let (start, last) = match is_done {
        true => (line.len(), String::new()),
        false => {
            let last = words.pop().expect("there is a last one");
            (last.start, last.text)
        }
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
    let starts = all.iter().filter(|name| name.starts_with(&last));
    let mut choices: Vec<String> = starts.take(MAX_CHOICES).cloned().collect();
    if choices.is_empty() {
        let within = all.iter().filter(|name| contains(name, &last));
        choices = within.take(MAX_CHOICES).cloned().collect();
    }
    Completion { start, choices }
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
