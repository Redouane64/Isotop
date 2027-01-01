// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Runs a program that is installed on this computer, such as Blender or Git, within
//! limits and in a private folder that is removed afterwards.

mod all;
mod folder;
mod run;

pub use all::end_everything;
pub use folder::Folder;
pub use run::{Ended, Input, Limits, Output, run};

/// What went wrong, and what a person can do about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub message: String,
    pub fix: String,
}

impl Problem {
    pub fn new(message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            fix: fix.into(),
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}: {}", self.message, self.fix)
    }
}

impl std::error::Error for Problem {}
