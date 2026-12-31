// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The game that someone tries out from the window. It is this same program in a
//! process of its own, so that a crash of the game loses no work.

use super::look::Look;
use serde_json::json;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

pub struct Trial {
    process: Child,
    /// All that the game wrote, once it is over.
    answer: Receiver<Vec<u8>>,
}

impl Trial {
    pub fn start(
        program: &Path,
        workspace: &Path,
        project: &str,
        map: &str,
        look: &Look,
    ) -> io::Result<Self> {
        let input = json!({
            "folder": project,
            "map": map,
            "start": {
                "position": look.eye.to_array(),
                "facing": look.yaw.to_degrees().rem_euclid(360.0),
                "pitch": look.pitch.to_degrees(),
            },
        });
        let mut process = Command::new(program)
            .arg("--workspace")
            .arg(workspace)
            .args(["--json", "play-map", "--input", &input.to_string()])
            .stdin(Stdio::null())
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
