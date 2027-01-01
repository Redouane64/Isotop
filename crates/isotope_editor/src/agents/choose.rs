// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Decides which project the agent works on.

use crate::agents::announce::Announcement;
use std::path::{Path, PathBuf};

/// All paths are as [`std::fs::canonicalize`] says them.
pub struct Situation<'a> {
    /// Where the agent runs.
    pub started_in: &'a Path,
    /// The project that `choose-project` was called with.
    pub chosen: Option<&'a Path>,
    /// The one that the agent worked on last.
    pub last: Option<&'a Path>,
    pub open: &'a [Announcement],
    /// From [`nearby`].
    pub nearby: &'a [PathBuf],
}

#[derive(Clone, PartialEq)]
pub enum Target {
    /// In this window of the editor, which has an address.
    Window(Announcement),
    /// Without a window.
    Alone(PathBuf),
}

#[derive(Debug, PartialEq)]
pub enum Unclear {
    /// It is open in a window that lets no agents in.
    Closed(PathBuf),
    /// The agent has to choose one of them.
    Several(Vec<PathBuf>),
    /// There is no project.
    Nothing,
}

pub fn choose(_situation: &Situation) -> Result<Target, Unclear> {
    todo!("#288")
}

/// The project that `folder` is in, or else those in it, at most two levels down.
pub fn nearby(_folder: &Path) -> Vec<PathBuf> {
    todo!("#288")
}
