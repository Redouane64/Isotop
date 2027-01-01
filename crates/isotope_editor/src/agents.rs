// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets an agent that was set up once find whatever is open. `docs/agents.md` describes it
//! for people.
//!
//! An agent starts the [`helper`], which finds the window of the editor by what that
//! [announces](announce), [chooses](choose) a project, and passes the calls on.

pub mod announce;
pub mod choose;
pub mod helper;
mod place;
pub mod remembered;
pub mod setup;

use std::path::PathBuf;

/// Where the files of this module are. `None` if the system does not say where this person's
/// files belong.
pub fn folder() -> Option<PathBuf> {
    Some(project::user_folder()?.join("agents"))
}
