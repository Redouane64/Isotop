// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A folder that exists as long as a program works.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use crate::all;

pub struct Folder(PathBuf);

impl Folder {
    /// `program` is part of its name, so that people know where it comes from.
    pub fn new(program: &str) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        #[allow(unused_mut)] // Only Unix changes it.
        let mut builder = fs::DirBuilder::new();
        // It can hold a script that will run, so nobody else may write into it.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        let mut all = all::lock();
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("isotope-{program}-{}-{number}", std::process::id());
            let path = std::env::temp_dir().join(name);
            match builder.create(&path) {
                Ok(()) => {
                    all.folders.push(path.clone());
                    return Ok(Self(path));
                }
                // Left over from a crash.
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The bytes of all files in it. What disappears meanwhile doesn't count.
    pub fn size(&self) -> u64 {
        size(&self.0)
    }
}

fn size(folder: &Path) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        // Not `DirEntry::metadata`: on Windows, it doesn't see how an open file grows.
        .map(|entry| match fs::symlink_metadata(entry.path()) {
            Ok(data) if data.is_dir() => size(&entry.path()),
            Ok(data) => data.len(),
            Err(_) => 0,
        })
        .sum()
}

impl Drop for Folder {
    fn drop(&mut self) {
        remove(&self.0);
        all::lock().folders.retain(|path| *path != self.0);
    }
}

pub(crate) fn remove(folder: &Path) {
    // A program that was ended can still write or have files open for a moment.
    for _ in 0..20 {
        match fs::remove_dir_all(folder) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => return,
        }
    }
    tracing::warn!("a temporary folder can't be removed");
}
