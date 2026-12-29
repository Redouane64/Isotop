// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fmt;

/// Something in a file that its author has to correct. Whoever reports it knows
/// the name of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    /// Where it is, if the file has lines.
    pub line: Option<usize>,
    /// Never holds a full path, which could name a person.
    pub message: String,
    /// What to do about it, if that is known.
    pub fix: Option<String>,
}

impl Mistake {
    pub fn with_fix(message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            line: None,
            message: message.into(),
            fix: Some(fix.into()),
        }
    }
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl From<String> for Mistake {
    fn from(message: String) -> Self {
        Self {
            line: None,
            message,
            fix: None,
        }
    }
}

impl From<&str> for Mistake {
    fn from(message: &str) -> Self {
        String::from(message).into()
    }
}
