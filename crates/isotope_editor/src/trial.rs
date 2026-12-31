// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A game that someone tries out. It is this same program in a process of its own, so
//! that a crash of the game loses no work.

use serde_json::Value;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

/// The game closes when this is dropped. If it is started so that it ends with its
/// input, it also closes when this program crashes.
pub struct Trial {
    process: Child,
    /// All that the game wrote, once it is over.
    answer: Receiver<Vec<u8>>,
}

impl Trial {
    /// Runs a command of `program` that opens a window.
    pub fn start(
        program: &Path,
        workspace: &Path,
        command: &str,
        input: &Value,
    ) -> io::Result<Self> {
        let mut process = Command::new(program)
            .arg("--workspace")
            .arg(workspace)
            .args(["--json", command, "--input", &input.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (sender, answer) = channel();
        let mut output = process.stdout.take();
        let trial = Self { process, answer };
        std::thread::Builder::new()
            .name("game".into())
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

    /// `None` while people play, and then why the game failed, if it did.
    pub fn end(&mut self) -> Option<Result<(), String>> {
        let status = match self.process.try_wait() {
            Ok(status) => status?,
            Err(error) => return Some(Err(error.to_string())),
        };
        let answer = self.answer.recv().unwrap_or_default();
        Some(match status.success() {
            true => Ok(()),
            false => Err(reason(&answer).unwrap_or_else(|| status.to_string())),
        })
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        // It fails if the game is over, which is as good.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// What the command line answers to programs. `None` if the game had no chance to.
fn reason(answer: &[u8]) -> Option<String> {
    let error = commands::parse(answer).ok()?;
    let message = error["message"].as_str()?;
    Some(match error["fix"].as_str() {
        Some(fix) => format!("{message}: {fix}"),
        None => message.into(),
    })
}
