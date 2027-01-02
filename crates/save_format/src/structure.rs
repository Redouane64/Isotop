// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a file tells about itself, for `docs/save-structure.md` and the test that keeps old
//! files readable.

use crate::{Error, FORMAT, Info, Node, Part, State, Writer};

/// All parts of a file, each after the one that needs it first.
#[derive(Debug, Default)]
pub struct Structure {
    pub parts: Vec<Described>,
}

#[derive(Debug)]
pub struct Described {
    pub name: &'static str,
    /// The lines of its documentation.
    pub about: &'static [&'static str],
    pub form: Form,
    pub fields: Vec<Field>,
    pub retired: Vec<&'static str>,
}

/// What a part has of its fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// All of them.
    Record,
    /// Exactly one.
    Choice,
    /// The name of one, and nothing else.
    Word,
}

#[derive(Debug)]
pub struct Field {
    pub name: &'static str,
    /// Empty for a word.
    pub kind: String,
    /// What it is if the file doesn't have it. Without one, the file needs it.
    pub default: Option<String>,
    pub about: &'static [&'static str],
}

impl Structure {
    /// Everything that a file holds now.
    pub fn of_files() -> Self {
        let mut structure = Self::default();
        Info::describe(&mut structure);
        State::describe(&mut structure);
        structure
    }

    /// Returns whether it is new.
    pub(crate) fn add(
        &mut self,
        name: &'static str,
        about: &'static [&'static str],
        form: Form,
        fields: Vec<Field>,
        retired: &[&'static str],
    ) -> bool {
        let is_new = self.parts.iter().all(|part| part.name != name);
        if is_new {
            self.parts.push(Described {
                name,
                about,
                form,
                fields,
                retired: retired.to_vec(),
            });
        }
        is_new
    }

    /// One line for everything that files depend on, in the order of the alphabet.
    pub fn lines(&self) -> String {
        let mut lines = Vec::new();
        for part in &self.parts {
            for field in &part.fields {
                let default = field.default.as_ref();
                let default = default.map(|default| format!(" = {default}"));
                let default = default.unwrap_or_default();
                let (name, kind) = (field.name, &field.kind);
                lines.push(match part.form {
                    Form::Record => format!("{}.{name}: {kind}{default}", part.name),
                    Form::Choice => format!("{} can be {name:?}: {kind}", part.name),
                    Form::Word => format!("{} can be {name:?}", part.name),
                });
            }
            for name in &part.retired {
                lines.push(format!("{}.{name} is retired", part.name));
            }
        }
        lines.sort();
        format!("format {FORMAT}\n{}\n", lines.join("\n"))
    }
}

/// A value as text.
pub(crate) fn text(part: &impl Part) -> String {
    let mut writer = Writer::default();
    part.write(&mut writer);
    let bytes = writer.finish();
    let node = bytes.as_deref().map_err(Error::clone).and_then(Node::parse);
    node.map_or_else(|error| error.to_string(), |node| node.to_string())
}
