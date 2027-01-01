// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Whether the person lets agents into a project. This is not in the project, because one
//! from a stranger could then let agents in by itself.

use std::io;
use std::path::Path;

/// `project` is the folder as [`std::fs::canonicalize`] says it. `None` if the person never
/// said.
pub fn recall(_folder: &Path, _project: &Path) -> Option<bool> {
    todo!("#288")
}

pub fn remember(_folder: &Path, _project: &Path, _lets_in: bool) -> io::Result<()> {
    todo!("#288")
}
