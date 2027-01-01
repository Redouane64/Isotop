// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Runs the commands that can take minutes, such as those that wait for the network or
//! another program, in a process of their own. The window goes on meanwhile.

use super::*;
use std::collections::VecDeque;

/// `remove-package` is quick, but must not change the packages during `install-package`.
const SLOW: [&str; 4] = [
    "connect-claude-code",
    "find-package-versions",
    "install-package",
    "remove-package",
];

pub(super) fn is_slow(command: &str) -> bool {
    SLOW.contains(&command)
}

/// A command that someone at the window wants.
pub(super) struct Job {
    pub asker: Option<Asker>,
    pub request: Request,
    pub confirmed: bool,
}

/// One runs at a time, because two of them could change the same files. They end with the
/// window.
#[derive(Default)]
pub(super) struct Apart {
    running: Option<(Job, Trial)>,
    waiting: VecDeque<Job>,
}

impl Apart {
    pub fn add(&mut self, job: Job) {
        match job.confirmed {
            // It has waited for its turn already.
            true => self.waiting.push_front(job),
            false => self.waiting.push_back(job),
        }
    }

    /// What the bottom of the window says.
    pub fn running(&self) -> Option<String> {
        let (job, _) = self.running.as_ref()?;
        let mut text = format!("Running {}", job.request.command);
        if !self.waiting.is_empty() {
            text += &format!(", then {} more", self.waiting.len());
        }
        Some(text)
    }
}

impl Editor {
    /// Takes the answer of the command that ran, and starts the next one. Returns whether
    /// there was anything to do.
    pub(super) fn follow_apart(&mut self) -> bool {
        // The answer can be a question, and there is room for only one.
        if self.shown.dialog.is_some() {
            return false;
        }
        let apart = &mut self.shown.apart;
        if let Some((_, trial)) = &mut apart.running {
            let Some(result) = trial.end() else {
                return false;
            };
            if let Some((job, _)) = apart.running.take() {
                self.take_result(job, result);
            }
            return true;
        }
        let Some(job) = apart.waiting.pop_front() else {
            return false;
        };
        let Request { command, input } = &job.request;
        let workspace = &self.shown.workspace;
        match Trial::start(&self.program, workspace, command, input, job.confirmed) {
            Ok(trial) => apart.running = Some((job, trial)),
            Err(error) => {
                let error = Error::failed(format!("{command} can't start: {error}"));
                self.take_result(job, Err(error));
            }
        }
        true
    }

    /// Ends the command that runs. The next one starts soon.
    pub(super) fn stop_apart(&mut self) {
        let Some((job, mut trial)) = self.shown.apart.running.take() else {
            return;
        };
        if let Some(result) = trial.end() {
            // It was quicker than the person.
            return self.take_result(job, result);
        }
        drop(trial);
        tracing::info!(command = job.request.command, "stopped");
        // The asker may show that it still waits.
        let error = Error::failed(format!("{} was stopped", job.request.command));
        self.tell(job.asker, &job.request, Err(&error));
    }
}
