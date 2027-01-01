// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// Shows a folder to the person, in the program that the system has for that.
pub fn open_folder(folder: &Path) -> io::Result<()> {
    // Otherwise a path could be an address or an option of that program.
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let mut command = Command::new(program);
    command.arg(folder).stdin(Stdio::null());
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // It can stay open for long, and its success says nothing: Explorer never reports one.
    std::thread::spawn(move || child.wait());
    Ok(())
}
