// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays with scripts that keep what they get, instead of the real programs.

#![cfg(target_os = "linux")]

use audio_api::{Audition, Stream};
use audio_program::Programs;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// A script can't start while another test starts a process that inherits its open file.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Folder(PathBuf, #[expect(dead_code)] MutexGuard<'static, ()>);

impl Folder {
    fn new(test: &str) -> Self {
        let guard = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let name = format!("isotope-audition-{test}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        Self(folder, guard)
    }

    /// The script finds its folder in `$here`.
    fn add(&self, program: &str, script: &str) {
        let path = self.0.join(program);
        let script = format!("#!/bin/sh\nhere='{}'\n{script}\n", self.0.display());
        fs::write(&path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn programs(&self) -> Programs {
        Programs::new(vec![self.0.join("missing"), self.0.clone()])
    }

    fn read(&self, file: &str) -> Vec<u8> {
        fs::read(self.0.join(file)).unwrap_or_default()
    }

    fn text(&self, file: &str) -> String {
        String::from_utf8(self.read(file)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Counts up in the left ear and down in the right one.
struct Counting {
    at: i16,
    end: i16,
}

impl Stream for Counting {
    fn rate(&self) -> u32 {
        22_050
    }

    fn read(&mut self, out: &mut Vec<[i16; 2]>) {
        let end = self.end.min(self.at.saturating_add(1000));
        out.extend((self.at..end).map(|i| [i, -i]));
        self.at = end;
    }

    fn rewind(&mut self) {
        self.at = 0;
    }
}

struct Endless;

impl Stream for Endless {
    fn rate(&self) -> u32 {
        48_000
    }

    fn read(&mut self, out: &mut Vec<[i16; 2]>) {
        out.extend([[1, 1]; 1000]);
    }

    fn rewind(&mut self) {}
}

fn counting(end: i16) -> Box<Counting> {
    Box::new(Counting { at: 0, end })
}

fn samples(end: i16) -> Vec<u8> {
    let samples = (0..end).flat_map(|i| [i, -i]);
    samples.flat_map(i16::to_le_bytes).collect()
}

fn wait_for(what: &str, mut is_there: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_there() {
        assert!(start.elapsed() < Duration::from_secs(20), "no {what}");
        sleep(Duration::from_millis(5));
    }
}

fn problem(programs: &Programs) -> String {
    wait_for("problem", || programs.problem().is_some());
    programs.problem().unwrap()
}

fn is_there(process: &str) -> bool {
    Path::new("/proc").join(process.trim()).exists()
}

#[test]
fn a_program_gets_every_sample_and_leaves_no_process() {
    let folder = Folder::new("samples");
    let keep = "echo \"$@\" > $here/options; echo $$ > $here/process\n\
        cat > $here/part; mv $here/part $here/heard";
    folder.add("aplay", keep);
    folder.add("pw-cat", keep);
    let mut programs = folder.programs();
    // More than fits between two processes at once.
    programs.play(counting(30_000));
    wait_for("samples", || folder.0.join("heard").exists());
    assert!(folder.read("heard") == samples(30_000));
    let options = "--playback --raw --format=s16 --channels=2 - --rate=22050\n";
    assert_eq!(folder.text("options"), options);
    let process = folder.text("process");
    wait_for("end of the process", || !is_there(&process));
    assert_eq!(programs.problem(), None);
}

#[test]
fn another_sound_or_the_end_of_the_program_stops_the_last_one() {
    let folder = Folder::new("stop");
    folder.add(
        "pacat",
        "echo $$ > $here/new; mv $here/new $here/process\nexec cat > /dev/null",
    );
    let mut programs = folder.programs();
    let play = |programs: &mut Programs| {
        programs.play(Box::new(Endless));
        wait_for("process", || folder.0.join("process").exists());
        let process = folder.text("process");
        fs::remove_file(folder.0.join("process")).unwrap();
        assert!(is_there(&process));
        process
    };
    let first = play(&mut programs);
    let second = play(&mut programs);
    assert!(!is_there(&first));
    assert!(is_there(&second));
    assert_eq!(programs.problem(), None);
    drop(programs);
    assert!(!is_there(&second));
}

#[test]
fn the_next_program_plays_all_of_it_if_one_fails() {
    let folder = Folder::new("next");
    // Takes some of it first.
    folder.add("pacat", "head -c 100 > /dev/null; echo refused >&2; exit 1");
    folder.add("aplay", "cat > $here/part; mv $here/part $here/heard");
    let mut programs = folder.programs();
    programs.play(counting(30_000));
    wait_for("samples", || folder.0.join("heard").exists());
    assert!(folder.read("heard") == samples(30_000));
    assert_eq!(programs.problem(), None);
}

#[test]
fn a_problem_says_what_to_do_or_what_the_programs_said() {
    let folder = Folder::new("problems");
    let mut programs = folder.programs();
    programs.play(counting(10));
    let missing = problem(&programs);
    assert!(missing.contains("install `pacat`"), "{missing}");

    folder.add(
        "pacat",
        "echo 'Connection refused' >&2; echo more >&2; exit 1",
    );
    folder.add("aplay", "exit 0");
    programs.play(counting(30_000));
    assert_eq!(
        problem(&programs),
        "`pacat` failed: Connection refused; \
         `aplay` failed: it ended too early, with exit status: 0"
    );
    // The next sound starts without it.
    folder.add("pacat", "exec cat > /dev/null");
    programs.play(Box::new(Endless));
    assert_eq!(programs.problem(), None);
}
