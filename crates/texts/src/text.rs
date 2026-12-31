// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::borrow::Cow;
use std::fmt;

/// A text with changing parts, such as `{count} minutes ago`. It is put together only
/// when somebody reads it, because the language decides on the order.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    written: Cow<'static, str>,
    values: Vec<(&'static str, Value)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    /// Such as a number or a name, which is the same in every language.
    Fixed(String),
    Text(Text),
}

impl Text {
    pub fn new(written: impl Into<Cow<'static, str>>) -> Self {
        Self {
            written: written.into(),
            values: Vec::new(),
        }
    }

    pub fn with(mut self, name: &'static str, value: impl fmt::Display) -> Self {
        self.values.push((name, Value::Fixed(value.to_string())));
        self
    }

    /// The part is translated too.
    pub fn with_text(mut self, name: &'static str, text: impl Into<Text>) -> Self {
        self.values.push((name, Value::Text(text.into())));
        self
    }

    /// `translate` returns what to show for a text without its values.
    pub fn translated(&self, translate: &dyn Fn(&str) -> String) -> String {
        fill(&translate(&self.written), |name| {
            let (_, value) = self.values.iter().find(|(other, _)| *other == name)?;
            Some(match value {
                Value::Fixed(value) => value.clone(),
                Value::Text(text) => text.translated(translate),
            })
        })
    }
}

/// As it is written, with its values.
impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.translated(&str::to_string))
    }
}

impl From<&'static str> for Text {
    fn from(text: &'static str) -> Self {
        Self::new(text)
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

/// The names of the changing parts in a text, in their order: `count` for `{count}`.
/// They have only small letters, digits and `_`.
pub fn placeholders(text: &str) -> impl Iterator<Item = &str> {
    pieces(text).filter_map(|piece| match piece {
        Piece::Placeholder(name) => Some(name),
        Piece::Plain(_) => None,
    })
}

/// Puts the values into a text. What is unknown stays, and nobody looks for more
/// placeholders in the values.
pub fn fill(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut filled = String::new();
    for piece in pieces(text) {
        match piece {
            Piece::Plain(plain) => filled += plain,
            Piece::Placeholder(name) => match value(name) {
                Some(value) => filled += &value,
                None => filled += &format!("{{{name}}}"),
            },
        }
    }
    filled
}

enum Piece<'a> {
    Plain(&'a str),
    Placeholder(&'a str),
}

fn pieces(text: &str) -> impl Iterator<Item = Piece<'_>> {
    text.split_inclusive('}').flat_map(|part| {
        let found = part
            .strip_suffix('}')
            .and_then(|part| part.rsplit_once('{'));
        match found.filter(|(_, name)| is_name(name)) {
            Some((before, name)) => [Some(Piece::Plain(before)), Some(Piece::Placeholder(name))],
            None => [Some(Piece::Plain(part)), None],
        }
        .into_iter()
        .flatten()
    })
}

fn is_name(name: &str) -> bool {
    let is_fine = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    !name.is_empty() && name.bytes().all(is_fine)
}
