// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text file with a translation. It can come from a stranger.

use std::borrow::Cow;
use std::collections::BTreeMap;

use project::{Checked, Error, Line, Rule, SettingsFile, line_at};
use serde::Deserialize;
use serde_spanned::Spanned;

use crate::placeholders;

/// What to show instead of each text. The default leaves all as they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Translation(BTreeMap<String, String>);

/// A whole file.
#[derive(Clone, Debug)]
pub struct TranslationFile {
    /// Of the language, as those who speak it write it.
    pub name: Line,
    pub translation: Translation,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: Line,
    #[serde(default)]
    texts: BTreeMap<String, Spanned<Shown>>,
}

impl SettingsFile for File {
    const FILE: &str = "translation";
    const MAX_BYTES: usize = 512 * 1024;
    const REQUIRED: &[(&str, &str)] = &[(
        "name",
        "the name of the language, as those who speak it write it",
    )];
}

struct ShownRule;
type Shown = Checked<ShownRule>;

impl Rule for ShownRule {
    const EXPECTED: &str = "a text of 1 to 2000 characters without tabs and control codes";

    fn allows(text: &str) -> bool {
        (1..=Translation::MAX_CHARS).contains(&text.chars().count())
            && !text.contains(|c: char| c.is_control() && c != '\n')
    }
}

impl TranslationFile {
    pub const MAX_BYTES: usize = File::MAX_BYTES;

    pub fn read(file: &[u8]) -> Result<Self, Error> {
        let File { name, texts } = project::parse(file)?;
        for (written, shown) in &texts {
            let known: Vec<&str> = placeholders(written).collect();
            let unknown = placeholders(shown.get_ref()).find(|name| !known.contains(name));
            if let Some(unknown) = unknown {
                let known: Vec<_> = known.iter().map(|name| format!("{{{name}}}")).collect();
                return Err(Error {
                    file: File::FILE.into(),
                    line: Some(line_at(file, shown.span().start)),
                    message: format!("the text on the left has no {{{unknown}}}"),
                    fix: Some(match known.is_empty() {
                        true => "remove it".into(),
                        false => format!("use only {}", known.join(", ")),
                    }),
                });
            }
        }
        let texts = texts.into_iter();
        let texts = texts.map(|(written, shown)| (written, shown.get_ref().to_string()));
        Ok(Self {
            name,
            translation: Translation(texts.collect()),
        })
    }
}

impl Translation {
    pub const MAX_CHARS: usize = 2000;

    /// The same text if there is no other.
    pub fn translate<'a>(&'a self, text: &'a str) -> Cow<'a, str> {
        self.get(text).unwrap_or(text).into()
    }

    pub fn get(&self, text: &str) -> Option<&str> {
        self.0.get(text).map(String::as_str)
    }

    /// Each text as it is written, and what to show instead.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(written, shown)| (&**written, &**shown))
    }
}
