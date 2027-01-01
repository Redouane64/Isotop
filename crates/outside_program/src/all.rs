// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Knows what has to end together with this program.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use crate::{folder, run};

pub(crate) struct All {
    /// The numbers of programs that nothing has waited for yet, so they are not used again.
    pub programs: Vec<u32>,
    pub folders: Vec<PathBuf>,
}

static ALL: Mutex<All> = Mutex::new(All {
    programs: Vec::new(),
    folders: Vec::new(),
});

pub(crate) fn lock() -> MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ends all programs that run, and removes all folders. Only for a program that exits
/// right afterwards: whoever uses this crate then waits forever, so nothing new starts
/// and nobody takes the end for a failure.
pub fn end_everything() {
    let all = lock();
    all.programs
        .iter()
        .for_each(|program| run::end_all(*program));
    all.folders.iter().for_each(|path| folder::remove(path));
    std::mem::forget(all);
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Folder, Input, Limits, Output, run};
    use std::process::Command;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    /// It is the end of a whole program, so this starts another one for it.
    #[test]
    fn nothing_is_left_of_a_program_that_ends_everything() {
        const PLACE: &str = "ISOTOPE_TEST_PLACE";
        if let Some(place) = std::env::var_os(PLACE).map(PathBuf::from) {
            let own = place.clone();
            let start = move |folder: Folder| {
                let mut command = Command::new("/bin/sh");
                command.args([
                    "-c",
                    "sleep 60 & echo $! > \"$PLACE.new\"; mv \"$PLACE.new\" \"$PLACE\"; wait",
                ]);
                command.env("PLACE", own);
                let limits = Limits {
                    time: Duration::from_secs(60),
                    folder_bytes: None,
                    memory_bytes: None,
                };
                let (input, output) = (Input::Nothing, Output::WithErrors);
                let _ = run(
                    command,
                    input,
                    output,
                    &folder,
                    limits,
                    &AtomicBool::new(false),
                );
                // It would say that it failed, but nobody may see that.
                std::process::exit(7);
            };
            let folder = Folder::new("test-all").unwrap();
            std::thread::spawn(move || start(folder));
            while !place.exists() {
                std::thread::sleep(Duration::from_millis(10));
            }
            end_everything();
            std::thread::sleep(Duration::from_millis(100));
            std::process::exit(0);
        }
        let folder = Folder::new("test").unwrap();
        let place = folder.path().join("number");
        let begin = Instant::now();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "all::tests::nothing_is_left_of_a_program_that_ends_everything",
            ])
            .env(PLACE, &place)
            .env("TMPDIR", folder.path())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
        assert!(begin.elapsed() < Duration::from_secs(20));
        let number = std::fs::read_to_string(place).unwrap();
        let is_gone = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            // SAFETY: signal 0 only asks whether the program exists.
            unsafe { libc::kill(number.trim().parse().unwrap(), 0) != 0 }
        });
        assert!(is_gone, "{number} is still running");
        // Only the number.
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
