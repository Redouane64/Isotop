// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use project::ShortText;

use crate::{Setting, Value};

/// The file that a setting is stored in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Home {
    Player,
    Machine,
    Game,
}

impl Home {
    pub const ALL: [Self; 3] = [Self::Player, Self::Machine, Self::Game];
}

/// Which values a setting can have.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Switch,
    Number { min: f64, max: f64, step: f64 },
    Choice(Vec<(String, String)>),
    Text,
}

#[derive(Clone, Debug)]
pub struct Known {
    pub name: String,
    pub label: Option<String>,
    pub kind: Kind,
    pub usual: Value,
    pub home: Home,
    /// Where it is in the file: the tables around it, and its name there.
    pub path: Vec<String>,
    /// What the player chose. This game may not allow it.
    pub stored: Option<Value>,
    pub is_unsaved: bool,
    /// See [`crate::Look`].
    pub changed: u64,
}

impl Known {
    pub fn new(name: &str, kind: Kind, usual: Value, home: Home, path: &[&str]) -> Self {
        Self {
            name: name.into(),
            label: None,
            kind,
            usual,
            home,
            path: path.iter().map(|part| part.to_string()).collect(),
            stored: None,
            is_unsaved: false,
            changed: 1,
        }
    }

    /// Without a trial.
    pub fn value(&self) -> Value {
        match (&self.stored, &self.kind) {
            // Another game may allow more.
            (Some(Value::Number(n)), Kind::Number { min, max, .. }) => {
                Value::Number(n.max(*min).min(*max))
            }
            (Some(stored), kind) if kind.allows(stored) => stored.clone(),
            _ => self.usual.clone(),
        }
    }
}

impl Kind {
    pub fn allows(&self, value: &Value) -> bool {
        match (self, value) {
            (Self::Switch, Value::Switch(_)) => true,
            (Self::Number { min, max, .. }, Value::Number(n)) => (*min..=*max).contains(n),
            (Self::Choice(choices), Value::Text(text)) => {
                choices.iter().any(|(choice, _)| choice == text)
            }
            (Self::Text, Value::Text(text)) => ShortText::new(text).is_some(),
            _ => false,
        }
    }

    pub fn expected(&self) -> String {
        match self {
            Self::Switch => "true or false".into(),
            Self::Number { min, max, .. } => format!("a number from {min} to {max}"),
            Self::Choice(choices) => {
                let names: Vec<&str> = choices.iter().map(|(name, _)| &**name).collect();
                format!("one of {}", names.join(", "))
            }
            Self::Text => ShortText::EXPECTED.into(),
        }
    }

    /// `value` is of this kind.
    pub fn with(&self, value: Value) -> Setting {
        match (self, value) {
            (Self::Number { min, max, step }, Value::Number(value)) => Setting::Number {
                value,
                min: *min,
                max: *max,
                step: *step,
            },
            (Self::Choice(choices), Value::Text(value)) => Setting::Choice {
                value,
                choices: choices.clone(),
            },
            (_, Value::Text(value)) => Setting::Text {
                value,
                max_chars: ShortText::MAX_CHARS,
            },
            (_, value) => Setting::Switch(value == Value::Switch(true)),
        }
    }
}
