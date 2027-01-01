// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A command that this same program runs in a process of its own: a game that someone tries
//! out, so that a crash of it loses no work, or what would keep the window waiting.

use commands::Error;
use serde_json::Value;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// How long a command gets to end by itself.
const TO_END: Duration = Duration::from_secs(1);

/// The command ends when this is dropped, and also when this program crashes, because its
/// input ends then.
pub struct Trial {
    process: Child,
    /// All that it wrote, once it is over.
    answer: Receiver<Vec<u8>>,
}

impl Trial {
    /// Runs a command of `program`. `confirmed` is whether the person agreed to this very
    /// call.
    pub fn start(
        program: &Path,
        workspace: &Path,
        command: &str,
        input: &Value,
        confirmed: bool,
    ) -> io::Result<Self> {
        let mut process = Command::new(program)
            .arg("--workspace")
            .arg(workspace)
            .args(["--json", "--until-input-ends"])
            .args(confirmed.then_some("--confirm"))
            .args([command, "--input", &input.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (sender, answer) = channel();
        let mut output = process.stdout.take();
        let trial = Self { process, answer };
        std::thread::Builder::new()
            .name("trial".into())
            .spawn(move || {
                let mut text = Vec::new();
                if let Some(output) = &mut output {
                    // Whatever arrived before an error still counts.
                    let _ = output.read_to_end(&mut text);
                }
                let _ = sender.send(text);
            })?;
        Ok(trial)
    }

    /// `None` while it runs, and then what it answered.
    pub fn end(&mut self) -> Option<Result<Value, Error>> {
        let status = match self.process.try_wait() {
            Ok(status) => status?,
            Err(error) => return Some(Err(Error::failed(error))),
        };
        let answer = self.answer.recv().unwrap_or_default();
        Some(read(&answer, status.success()).unwrap_or_else(|| {
            let message = format!("the program ended without an answer ({status})");
            Err(Error::failed(message))
        }))
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        // Without its input, it ends what it has started, and then itself.
        drop(self.process.stdin.take());
        let start = Instant::now();
        while start.elapsed() < TO_END {
            if let Ok(Some(_)) = self.process.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // It fails if the command is over, which is as good.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// What the command line answers to programs. `None` if it had no chance to.
fn read(answer: &[u8], is_done: bool) -> Option<Result<Value, Error>> {
    let answer = serde_json::from_slice(answer).ok()?;
    match is_done {
        true => Some(Ok(answer)),
        false => Error::from_json(&answer).map(Err),
    }
}

/// In one line, with what to do about it.
pub fn in_words(error: &Error) -> String {
    match error {
        Error::Failed { fix: Some(fix), .. } => format!("{error}: {fix}"),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_line::Answer;
    use serde_json::json;

    #[test]
    fn answers_of_the_command_line_come_back_as_they_were() {
        assert_eq!(read(b"{\"a\":1}\n", true), Some(Ok(json!({ "a": 1 }))));
        let errors = [
            Error::NeedsConfirmation {
                command: "remove-package".into(),
                reason: Some("it is still used".into()),
            },
            Error::NeedsConfirmation {
                command: "delete-file".into(),
                reason: None,
            },
            Error::Failed {
                message: "is not there".into(),
                file: Some("a.package".into()),
                line: Some(3),
                fix: Some("choose another".into()),
            },
            crate::command_line::wrong("package", "a file", "nothing"),
        ];
        for error in errors {
            let answer = Answer::error(&error, true).text;
            assert_eq!(read(answer.as_bytes(), false), Some(Err(error)));
        }
    }

    #[test]
    fn a_crash_says_what_to_do_and_rubbish_is_no_answer() {
        let crash = br#"{"error":"crashed","message":"it crashed","fix":"read the report"}"#;
        let error = read(crash, false).unwrap().unwrap_err();
        assert_eq!(in_words(&error), "it crashed: read the report");
        for (rubbish, is_done) in [("", true), ("", false), ("{", true), ("[1]", false)] {
            assert_eq!(read(rubbish.as_bytes(), is_done), None, "{rubbish}");
        }
    }
}
