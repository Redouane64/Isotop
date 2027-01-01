// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::live::lock;
use crate::source::read_file;
use crate::{Asset, Error};

/// Before there is more, the files that nobody used for the longest time are deleted.
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// The part of the limit that can be written before the folder is listed again.
const SHARE: u64 = 16;
/// The date of a file says when it was last used, but no more precisely than this, so that
/// reading it again soon costs nothing more.
const PRECISION: Duration = Duration::from_secs(10 * 60);
pub const ENDING: &str = "asset";
const UNFINISHED: &str = "part";

/// A folder of engine files, each named after everything it was made from. So
/// one is never out of date, and any number of programs and projects can share
/// the folder. It can be deleted at any time.
pub struct Cache {
    folder: PathBuf,
    max_bytes: u64,
    /// By this program, since it last deleted old files. Each program only counts its own,
    /// so together they can pass the limit by this much each.
    written: Mutex<u64>,
    failed: AtomicBool,
}

impl Cache {
    /// Creates the folder if needed. It must belong to the user and not lie in
    /// a project: one from a stranger could bring files, or a link to write
    /// through.
    pub fn open(folder: &Path) -> io::Result<Self> {
        Self::with_limit(folder, MAX_BYTES)
    }

    fn with_limit(folder: &Path, max_bytes: u64) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        shrink(folder, max_bytes - max_bytes / SHARE)?;
        Ok(Self {
            folder: folder.into(),
            max_bytes,
            written: Mutex::new(0),
            failed: AtomicBool::new(false),
        })
    }

    pub(crate) fn read(&self, key: &str, max: usize) -> Result<Vec<u8>, Error> {
        let path = self.path(key);
        let file = read_file(&path, max)?;
        // If it fails, the file may only be deleted too early.
        let _ = mark_used(&path);
        Ok(file)
    }

    /// A failure costs only time, so it is logged once and otherwise ignored.
    pub(crate) fn write(&self, key: &str, file: &[u8]) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // Held until the file is there, or another thread could overlook it.
        let mut written = lock(&self.written);
        self.make_room(&mut written, file.len() as u64);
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

    fn make_room(&self, written: &mut u64, size: u64) {
        let share = self.max_bytes / SHARE;
        if *written + size > share {
            let room = share.max(size);
            // If the folder can't be listed, writing to it tells.
            let _ = shrink(&self.folder, self.max_bytes.saturating_sub(room));
            *written = 0;
        }
        *written += size;
    }

    fn path(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.{ENDING}"))
    }
}

/// Names the engine file that this recipe, which has a name and a version, makes
/// from this source.
pub fn key<T: Asset>((recipe, version): (&str, u32), source: &[u8]) -> String {
    let mut hash = Sha256::new();
    for name in [T::KIND, recipe] {
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name);
    }
    hash.update(T::FORMAT.to_le_bytes());
    hash.update(version.to_le_bytes());
    hash.update(source);
    hash.finalize().iter().fold(String::new(), |mut key, byte| {
        let _ = write!(key, "{byte:02x}");
        key
    })
}

fn mark_used(path: &Path) -> io::Result<()> {
    let now = SystemTime::now();
    let used = fs::metadata(path)?.modified()?;
    // One from the future would never be deleted.
    if now.duration_since(used).is_ok_and(|age| age < PRECISION) {
        return Ok(());
    }
    fs::File::options()
        .append(true)
        .open(path)?
        .set_modified(now)
}

/// Deletes the files that were not used for the longest time, until those that are left
/// have at most `max` bytes. Touches only files that a cache wrote, in case this is some other folder.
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
            let used = found.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((used, found.len(), path));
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

    #[test]
    fn a_long_session_stays_within_the_limit_and_keeps_what_it_uses() {
        const MAX: u64 = 10_000;
        let folder = std::env::temp_dir().join(format!("isotope-session-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let cache = Cache::with_limit(&folder, MAX).unwrap();
        let key = |number: u32| format!("{number:064}");
        let files = || fs::read_dir(&folder).unwrap().flatten();
        let mut most = 0;
        // Each file is written an hour after the one before it.
        for number in 0..300 {
            for file in files() {
                let file = fs::File::options().append(true).open(file.path()).unwrap();
                let used = file.metadata().unwrap().modified().unwrap();
                file.set_modified(used - Duration::from_secs(60 * 60))
                    .unwrap();
            }
            if number > 0 {
                assert!(cache.read(&key(0), 1000).is_ok(), "after {number}");
            }
            cache.write(&key(number), &[0; 100]);
            let total = files().map(|file| file.metadata().unwrap().len()).sum();
            assert!(total <= MAX, "{total} after {number}");
            most = most.max(total);
        }
        assert!(most > MAX * 8 / 10, "only {most}");
        assert_eq!(cache.read(&key(1), 1000), Err(Error::Missing));
        assert!(cache.read(&key(299), 1000).is_ok());

        // Larger than what is written between two looks at the folder.
        cache.write(&key(300), &[0; 5000]);
        assert!(
            files()
                .map(|file| file.metadata().unwrap().len())
                .sum::<u64>()
                <= MAX
        );
        assert!(cache.read(&key(0), 1000).is_ok());
        fs::remove_dir_all(&folder).unwrap();
    }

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
