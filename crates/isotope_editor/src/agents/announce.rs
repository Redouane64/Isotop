// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How the window tells helpers that it is there. Each window has a file of its own, which
//! only this person can read, and a lock that the system releases when the program ends,
//! however that happens.

use mcp::client::Address;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq)]
pub struct Announcement {
    /// The folder of the open project, as [`std::fs::canonicalize`] says it.
    pub project: PathBuf,
    /// `None` while the person lets no agents in.
    pub address: Option<Address>,
}

/// Dropping it takes the announcement back.
pub struct Announced {}

/// `folder` is made if it is missing.
pub fn announce(_folder: &Path, _announcement: &Announcement) -> io::Result<Announced> {
    todo!("#288")
}

/// What the windows that are open now announce, in an order that stays the same. Leaves out
/// what can't be read, and removes what programs left that crashed.
pub fn find(_folder: &Path) -> Vec<Announcement> {
    todo!("#288")
}
