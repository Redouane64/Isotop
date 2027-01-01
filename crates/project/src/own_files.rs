// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A person's own files, outside of any project.
//!
//! The program or the computer can stop at any moment. So each file is written under
//! another name first, and only then gets its own.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::process;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Of files that are still being written.
const NEW: &str = ".new";

/// Creates or replaces a file. Whatever happens, it then has either its old contents or
/// all of the new ones. The folder must exist, and other programs can do the same at any
/// time.
pub fn replace_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, bytes, OpenOptions::new())
}

/// The same, but on Linux and macOS, only its owner can read it. On Windows the rights of
/// the folder decide.
pub fn replace_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg_attr(not(unix), expect(unused_mut))]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    replace(path, bytes, options)
}

fn replace(path: &Path, bytes: &[u8], options: OpenOptions) -> io::Result<()> {
    // Where locks don't work, two programs can get here at once.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let (process, count) = (process::id(), COUNT.fetch_add(1, Relaxed));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let new = path.with_file_name(format!(".{name}-{process}-{count}{NEW}"));
    if let Err(error) = write_new(&new, bytes, options).and_then(|()| fs::rename(&new, path)) {
        let _ = fs::remove_file(&new);
        return Err(error);
    }
    // On Linux and macOS, only this puts the new name on the disk. Windows can't.
    if let Some(folder) = path.parent() {
        let _ = File::open(folder).and_then(|folder| folder.sync_all());
    }
    Ok(())
}

fn write_new(path: &Path, bytes: &[u8], mut options: OpenOptions) -> io::Result<()> {
    let mut file = options.write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    // Otherwise the new name could reach the disk before the contents.
    file.sync_all()
}

/// Waits for other programs that change files in this folder, until what it returns is
/// gone. Also removes what one left that stopped during [`replace_file`]. `None` where
/// the system can't lock.
pub fn lock_folder(folder: &Path) -> Option<File> {
    let mut options = OpenOptions::new();
    let options = options.write(true).create(true).truncate(false);
    let lock = options.open(folder.join(".lock")).ok()?;
    lock.lock().ok()?;
    for entry in fs::read_dir(folder).ok()?.flatten() {
        let name = entry.file_name();
        let is_left = |name: &str| name.starts_with('.') && name.ends_with(NEW);
        if name.to_str().is_some_and(is_left) {
            let _ = fs::remove_file(entry.path());
        }
    }
    Some(lock)
}
