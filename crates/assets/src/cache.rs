// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::importer::Importer;
use crate::source::read_file;
use crate::{Asset, Error};

/// When a cache is opened, the oldest files above this are deleted.
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const ENDING: &str = "asset";
const UNFINISHED: &str = "part";

/// A folder of engine files, each named after everything it was made from. So
/// one is never out of date, and any number of programs and projects can share
/// the folder. It can be deleted at any time.
pub struct Cache {
    folder: PathBuf,
    failed: AtomicBool,
}

impl Cache {
    /// Creates the folder if needed. It must belong to the user and not lie in
    /// a project: one from a stranger could bring files, or a link to write
    /// through.
    pub fn open(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        shrink(folder, MAX_BYTES)?;
        Ok(Self {
            folder: folder.into(),
            failed: AtomicBool::new(false),
        })
    }

    pub(crate) fn read(&self, key: &str, max: usize) -> Result<Vec<u8>, Error> {
        read_file(&self.path(key), max)
    }

    /// A failure costs only time, so it is logged once and otherwise ignored.
    pub(crate) fn write(&self, key: &str, file: &[u8]) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Relaxed);
        let unfinished = format!("{key}.{}-{number}.{UNFINISHED}", std::process::id());
        let unfinished = self.folder.join(unfinished);
        // Renaming means that nobody ever finds half a file.
        let written =
            fs::write(&unfinished, file).and_then(|()| fs::rename(&unfinished, self.path(key)));
        if let Err(error) = written {
            let _ = fs::remove_file(&unfinished);
            if !self.failed.swap(true, Relaxed) {
                let error = error.kind().to_string();
                tracing::warn!(error, "converted assets can't be kept for the next time");
            }
        }
    }

    fn path(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.{ENDING}"))
    }
}

/// Names the engine file that this importer makes from this source file.
pub fn key<T: Asset>(importer: &Importer, source: &[u8]) -> String {
    let mut hash = Sha256::new();
    for name in [T::KIND, importer.name] {
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name);
    }
    hash.update(T::FORMAT.to_le_bytes());
    hash.update(importer.version.to_le_bytes());
    hash.update(source);
    hash.finalize().iter().fold(String::new(), |mut key, byte| {
        let _ = write!(key, "{byte:02x}");
        key
    })
}

/// Touches only files that a cache wrote, in case this is some other folder.
fn shrink(folder: &Path, max: u64) -> io::Result<()> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let ending = path.extension().unwrap_or_default();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let key = stem.split('.').next().unwrap_or_default();
        let ours = (ending == ENDING || ending == UNFINISHED)
            && key.len() == 64
            && key.bytes().all(|b| b.is_ascii_hexdigit());
        // Another program may delete the file at the same moment.
        if ours && let Ok(found) = fs::metadata(&path) {
            let changed = found.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((changed, found.len(), path));
        }
    }
    files.sort_by(|a, b| b.cmp(a));
    let mut total = 0;
    for (_, size, path) in files {
        total += size;
        if total > max {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_the_oldest_files_of_its_own_are_deleted() {
        let folder = std::env::temp_dir().join(format!("isotope-shrink-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let name = |digit: &str, end: &str| format!("{}{end}", digit.repeat(64));
        let files = [
            ("notes.asset".into(), 0),
            (name("a", ".asset"), 1),
            (name("b", ".12-0.part"), 2),
            (name("c", ".asset"), 3),
            (name("d", ".asset"), 4),
        ];
        for (name, age) in &files {
            let file = fs::File::create(folder.join(name)).unwrap();
            file.set_len(100).unwrap();
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + age);
            file.set_modified(time).unwrap();
        }
        shrink(&folder, 250).unwrap();
        let left = files.map(|(name, _)| folder.join(name).exists());
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(left, [true, false, false, true, true]);
    }
}
