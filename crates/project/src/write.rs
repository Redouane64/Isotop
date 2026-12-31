// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::process;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Creates or replaces a file of a person, and its folder if that is missing. If the
/// program or the computer stops on the way, the old one is still there. What was
/// written of the new one then stays beside it, with a dot in front and the ending
/// `.new`.
pub fn write_safely(folder: &Path, file: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    // Two programs can get here at once.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let (process, count) = (process::id(), COUNT.fetch_add(1, Relaxed));
    let new = folder.join(format!(".{file}-{process}-{count}.new"));
    let written = write_new(&new, bytes).and_then(|()| fs::rename(&new, folder.join(file)));
    if written.is_err() {
        let _ = fs::remove_file(&new);
        return written;
    }
    // On Linux and macOS, only this puts the new name on the disk. Windows can't.
    let _ = File::open(folder).and_then(|folder| folder.sync_all());
    Ok(())
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    // Otherwise the new name could reach the disk before the contents.
    file.sync_all()
}
