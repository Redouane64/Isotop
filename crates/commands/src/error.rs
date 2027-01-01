// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Why a command did not succeed. As JSON, `error` tells the cases apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum Error {
    UnknownCommand {
        command: String,
    },
    InvalidInput {
        problems: Vec<Problem>,
    },
    NeedsConfirmation {
        command: String,
        /// Why, if it does not always need one.
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The command itself failed.
    Failed {
        message: String,
        /// Where the mistake is, as the caller knows the file.
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<usize>,
        /// What to do about it, if that is known.
        #[serde(skip_serializing_if = "Option::is_none")]
        fix: Option<String>,
    },
}

/// One thing wrong with an input.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    /// Where, such as `size.width` or `points[2]`. `input` is the whole input.
    pub field: String,
    pub expected: String,
    pub found: String,
}

impl Error {
    pub fn failed(message: impl fmt::Display) -> Self {
        Self::Failed {
            message: message.to_string(),
            file: None,
            line: None,
            fix: None,
        }
    }

    /// For callers that are programs. Always has a `message`.
    pub fn to_json(&self) -> Value {
        let mut value = serde_json::to_value(self).expect("an error is plain data");
        value["message"] = match self {
            Self::Failed { message, .. } => message.clone(),
            _ => self.to_string(),
        }
        .into();
        value
    }

    /// What `to_json` made in another program. Of an error that is none of these, it keeps
    /// the `message` and the `fix`. `None` without a message.
    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |name: &str| value[name].as_str().map(String::from);
        let message = text("message")?;
        Some(Self::deserialize(value).unwrap_or_else(|_| Self::Failed {
            message,
            file: None,
            line: None,
            fix: text("fix"),
        }))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::UnknownCommand { command } => {
                write!(
                    f,
                    "there is no command {command:?}; list-commands shows them all"
                )
            }
            Self::InvalidInput { problems } => {
                for (i, problem) in problems.iter().enumerate() {
                    let Problem {
                        field,
                        expected,
                        found,
                    } = problem;
                    let separator = if i == 0 { "" } else { "\n" };
                    // A caller chooses the names of unknown fields; keep each on its line.
                    let field = field.escape_debug();
                    write!(f, "{separator}{field}: expected {expected}, found {found}")?;
                }
                Ok(())
            }
            Self::NeedsConfirmation { command, reason } => {
                write!(f, "{command} must be confirmed by the user before it runs")?;
                match reason {
                    Some(reason) => write!(f, ": {reason}"),
                    None => Ok(()),
                }
            }
            Self::Failed {
                message,
                file,
                line,
                ..
            } => {
                if let Some(file) = file {
                    write!(f, "{file}")?;
                    if let Some(line) = line {
                        write!(f, ", line {line}")?;
                    }
                    write!(f, ": ")?;
                }
                f.write_str(message)
            }
        }
    }
}

impl std::error::Error for Error {}

/// Why a command can't be added. These are mistakes in a module.
#[derive(Clone, Debug, PartialEq)]
pub enum RegisterError {
    InvalidName(String),
    Duplicate(String),
    InvalidDescription { command: String, why: String },
}

impl fmt::Display for RegisterError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::InvalidName(name) => write!(
                f,
                "command name {name:?} must be 1 to 64 lowercase letters, digits and hyphens, \
                 and not start with a hyphen"
            ),
            Self::Duplicate(name) => write!(f, "command {name} is already registered"),
            Self::InvalidDescription { command, why } => write!(f, "command {command}: {why}"),
        }
    }
}

impl std::error::Error for RegisterError {}

/// Keeps text from callers from flooding an error.
pub fn shorten(text: &str) -> String {
    match text.char_indices().nth(60) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}
