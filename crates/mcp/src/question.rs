// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Asks the person at this computer whether a command of an agent may run. The
//! answer goes from the program to the server, never through the connection.

use serde_json::Value;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Of what an agent wrote, this much is shown.
const MAX_INPUTS: usize = 8;
const MAX_NAME: usize = 40;
const MAX_VALUE: usize = 160;

/// Whether a command that needs a confirmation may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    /// Nobody was asked yet.
    Unasked,
    Allowed,
    Refused,
    /// There is nobody to ask.
    Nobody,
    /// Nobody answered in time.
    Late,
    /// The agent does not want it any more.
    Cancelled,
    /// The person is asked about something else.
    Busy,
    /// The last question was not allowed, just now.
    TooSoon,
}

/// The first answer counts.
type Answer = Arc<OnceLock<Permission>>;

/// Show it to the person. Dropping it says that there is nobody to ask.
#[derive(Debug)]
pub struct Question {
    pub command: String,
    /// What the command does, in the words of the program.
    pub description: String,
    /// What the agent wrote: a line for each input, short and without anything that
    /// controls a terminal or changes the order of letters. It can still pretend to
    /// be from the program, so show it as something that an agent wrote.
    pub input: Vec<String>,
    until: Instant,
    answer: Answer,
}

impl Question {
    /// Returns whether it counts. It doesn't after the time is up or the agent is gone.
    pub fn answer(&self, is_allowed: bool) -> bool {
        let answer = match is_allowed {
            true => Permission::Allowed,
            false => Permission::Refused,
        };
        self.is_open() && self.answer.set(answer).is_ok()
    }

    pub fn is_open(&self) -> bool {
        !self.left().is_zero() && self.answer.get().is_none()
    }

    /// How long the person still has to answer.
    pub fn left(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }
}

impl Drop for Question {
    fn drop(&mut self) {
        let _ = self.answer.set(Permission::Nobody);
    }
}

/// The side of the server. Dropping it withdraws the question.
pub(crate) struct Waiting {
    until: Instant,
    answer: Answer,
}

impl Waiting {
    pub fn end(&self) -> Option<Permission> {
        if Instant::now() >= self.until {
            let _ = self.answer.set(Permission::Late);
        }
        self.answer.get().copied()
    }

    pub fn cancel(&self) {
        let _ = self.answer.set(Permission::Cancelled);
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// What to ask the person.
pub struct Wanted {
    pub command: String,
    pub description: String,
    pub input: Vec<String>,
    /// The whole reason, if the command does not always need a confirmation.
    pub reason: Option<String>,
    /// How the agent names its call.
    pub id: Value,
}

impl Wanted {
    pub(crate) fn ask(self, until: Instant) -> (Question, Waiting) {
        let answer = Answer::default();
        let question = Question {
            command: self.command,
            description: self.description,
            input: self.input,
            until,
            answer: answer.clone(),
        };
        (question, Waiting { until, answer })
    }
}

/// Lines that are safe to show. Each says how much of it is missing.
pub(crate) fn lines(input: &Value) -> Vec<String> {
    let Some(fields) = input.as_object() else {
        return Vec::new();
    };
    let line = |(name, value): (&String, &Value)| {
        // As JSON, text has quotes around it and stays on one line.
        let value = harmless(&value.to_string(), MAX_VALUE);
        format!("{}: {value}", harmless(name, MAX_NAME))
    };
    let mut lines: Vec<_> = fields.iter().take(MAX_INPUTS).map(line).collect();
    if fields.len() > MAX_INPUTS {
        let more = fields.len() - MAX_INPUTS;
        lines.push(format!("… and {more} more inputs that are not shown"));
    }
    lines
}

/// Text of an agent that is safe to show: on one line, no longer than `max` characters,
/// and with codes for those that can't be seen.
pub fn harmless(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let mut out = String::new();
    for c in chars.by_ref().take(max) {
        match is_harmless(c) {
            true => out.push(c),
            false => out.extend(c.escape_debug()),
        }
    }
    match chars.count() {
        0 => out,
        more => format!("{out}… and {more} more characters that are not shown"),
    }
}

/// Not for control characters, and those that reverse the text after them.
pub(crate) fn is_harmless(c: char) -> bool {
    matches!(c, '"' | '\'' | '\\') || c.escape_debug().eq([c])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_an_agent_writes_is_shown_short_and_harmless() {
        let hostile = "a\n\u{1b}[2J\r\u{9b}2K\u{202e}\u{200b}\u{2028}b\u{301}é";
        let shown = lines(&json!({ "text": hostile, "size": [1, 2] }));
        let expected = [
            r#"text: "a\n\u001b[2J\r\u{9b}2K\u{202e}\u{200b}\u{2028}b\u{301}é""#,
            r"size: [1,2]",
        ];
        assert_eq!(shown, expected);

        let long = lines(&json!({ "text": "x".repeat(1000), "y".repeat(100): "\n" }));
        assert!(long[0].ends_with("x… and 842 more characters that are not shown"));
        assert!(long[1].contains("y… and 60 more characters that are not shown: \"\\n\""));

        let many: serde_json::Map<_, _> = (0..20).map(|i| (format!("n{i}"), json!(i))).collect();
        let many = lines(&many.into());
        assert_eq!(many.len(), MAX_INPUTS + 1);
        assert_eq!(many[8], "… and 12 more inputs that are not shown");
        assert!(lines(&json!("text")).is_empty());
    }

    #[test]
    fn only_the_first_answer_counts() {
        let wanted = || Wanted {
            command: "delete".into(),
            description: "Deletes.".into(),
            input: Vec::new(),
            reason: None,
            id: json!(1),
        };
        let soon = || Instant::now() + Duration::from_secs(60);
        let (question, waiting) = wanted().ask(soon());
        assert_eq!(waiting.end(), None);
        assert!(question.answer(false));
        assert!(!question.answer(true));
        assert_eq!(waiting.end(), Some(Permission::Refused));

        let (question, waiting) = wanted().ask(soon());
        waiting.cancel();
        assert!(!question.is_open() && !question.answer(true));
        assert_eq!(waiting.end(), Some(Permission::Cancelled));

        let (question, waiting) = wanted().ask(soon());
        drop(waiting);
        assert!(!question.answer(true));

        let (question, waiting) = wanted().ask(soon());
        drop(question);
        assert_eq!(waiting.end(), Some(Permission::Nobody));

        // Before the server has noticed that the time is up.
        let (question, waiting) = wanted().ask(Instant::now());
        assert!(!question.answer(true));
        assert_eq!(waiting.end(), Some(Permission::Late));
    }
}
