// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays with scripts that keep what they get, instead of the real programs.

#![cfg(target_os = "linux")]

use audio_api::*;
use audio_mixer::MixerModule;
use audio_program::{Programs, speakers};
use modules::{Module, Provides, RegisterError, Registry};
use std::any::Any;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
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

    fn folders(&self) -> Vec<PathBuf> {
        vec![self.0.join("missing"), self.0.clone()]
    }

    fn programs(&self) -> Programs {
        Programs::new(self.folders())
    }

    /// Has the programs here play what `feed` gives.
    fn open(&self, feed: &Arc<Counter>) -> Box<dyn Any> {
        (speakers(self.folders()).0)(feed.clone()).unwrap()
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

/// 100 ms, of 48,000 samples a second. Later than that, a shot no longer belongs to its flash.
const SHORT: usize = 4800;

/// Gives samples without a mixer.
#[derive(Default)]
struct Counter {
    /// How many it gave.
    count: AtomicUsize,
    problem: Mutex<Option<String>>,
}

impl Counter {
    fn problem(&self) -> String {
        wait_for("problem", || self.problem.lock().unwrap().is_some());
        self.problem.lock().unwrap().take().unwrap()
    }
}

impl Feed for Counter {
    fn set_rate(&self, rate: u32) -> Result<(), AudioError> {
        assert_eq!(rate, 48_000);
        Ok(())
    }

    fn fill(&self, out: &mut [[f32; 2]]) {
        out.fill([1.0, -1.0]);
        self.count.fetch_add(out.len(), Ordering::SeqCst);
    }

    fn fail(&self, why: &str) {
        *self.problem.lock().unwrap() = Some(why.into());
    }
}

/// Like the module of this crate, but with programs from a folder.
struct Fakes(Vec<PathBuf>);

impl Module for Fakes {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "fakes",
            version: "1",
            provides: &[Provides::Only("speakers")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(speakers(self.0.clone()))
    }
}

#[test]
fn a_game_is_heard_through_a_program_without_a_long_delay() {
    let folder = Folder::new("game");
    // It starts to listen when the sound plays already, so what comes first is the delay.
    folder.add(
        "pacat",
        "echo \"$@\" > $here/options; echo $$ > $here/process\n\
         while [ ! -e $here/listen ]; do sleep 0.01; done\n\
         head -c 200000 > $here/part; mv $here/part $here/heard; exec sleep 60",
    );
    let fakes = Fakes(folder.folders());
    let mut registry = modules::assemble(&[&MixerModule, &fakes]).unwrap();
    let mut audio: Box<dyn Audio> = registry.take().unwrap();
    audio.set_volume(Group::Effects, 1.0);
    wait_for("process", || folder.0.join("process").exists());
    // Silence fills what can wait to be heard.
    sleep(Duration::from_millis(200));
    let data = SoundData {
        rate: 48_000,
        samples: &[16_000; 100],
    };
    let play = Play {
        sound: audio.create_sound(&data).unwrap(),
        place: None,
        volume: 1.0,
        group: Group::Effects,
        priority: 0,
        repeat: true,
        muffled: 0.0,
    };
    audio.play(&play).unwrap();
    fs::write(folder.0.join("listen"), "").unwrap();
    wait_for("samples", || folder.0.join("heard").exists());

    let heard = folder.read("heard");
    let (samples, _) = heard.as_chunks::<2>();
    let samples: Vec<_> = samples.iter().map(|s| i16::from_le_bytes(*s)).collect();
    let (ears, _) = samples.as_chunks::<2>();
    assert_eq!(ears.len(), 50_000);
    let delay = ears.iter().position(|ears| *ears != [0, 0]).unwrap();
    assert!(delay < SHORT, "{delay} samples late");
    // Each ear gets half of the power.
    let all = |ears: &[i16; 2]| ears.iter().all(|s| (11_300..11_320).contains(s));
    assert!(ears[delay..].iter().all(all));
    let options = "--playback --raw --format=s16le --channels=2 --latency-msec=50 --rate=48000\n";
    assert_eq!(folder.text("options"), options);

    let process = folder.text("process");
    assert!(is_there(&process));
    drop(audio);
    assert!(!is_there(&process));
}

#[test]
fn little_is_calculated_ahead_of_a_slow_program() {
    let folder = Folder::new("slow");
    folder.add(
        "pacat",
        "head -c 96000 > /dev/null; echo > $here/waits; exec sleep 60",
    );
    let feed = Arc::new(Counter::default());
    let _open = folder.open(&feed);
    wait_for("pause", || folder.0.join("waits").exists());
    sleep(Duration::from_millis(200));
    let ahead = feed.count.load(Ordering::SeqCst) - 24_000;
    assert!(ahead < SHORT, "{ahead} samples wait");
}

#[test]
fn the_next_program_plays_a_game_if_one_fails() {
    let folder = Folder::new("next-speakers");
    let feed = Arc::new(Counter::default());
    let open = folder.open(&feed);
    let missing = feed.problem();
    assert!(missing.contains("install `pacat`"), "{missing}");
    drop(open);

    folder.add("pacat", "echo refused >&2; exit 1");
    folder.add("pw-cat", "echo \"$@\" > $here/options; exit 1");
    let open = folder.open(&feed);
    assert_eq!(
        feed.problem(),
        "`pacat` failed: refused; \
         `pw-cat` failed: it ended too early, with exit status: 1"
    );
    let options = "--playback --raw --format=s16 --channels=2 - --latency=50ms --rate=48000\n";
    assert_eq!(folder.text("options"), options);
    drop(open);

    folder.add(
        "aplay",
        "echo \"$@\" > $here/options; head -c 8000 > $here/part\n\
         mv $here/part $here/heard; exec sleep 60",
    );
    let _open = folder.open(&feed);
    wait_for("samples", || folder.0.join("heard").exists());
    let loudest = [32767_i16, -32767].map(i16::to_le_bytes).concat();
    assert!(folder.read("heard") == loudest.repeat(2000));
    let options = "--quiet --file-type=raw --format=S16_LE --channels=2 \
        --buffer-time=50000 --rate=48000\n";
    assert_eq!(folder.text("options"), options);
    assert!(feed.problem.lock().unwrap().is_none());
}

/// Such as when the sound system starts again. The first program is then the best again.
#[test]
fn no_other_program_is_tried_after_one_that_has_worked() {
    let folder = Folder::new("worked");
    folder.add(
        "pacat",
        "head -c 500000 > /dev/null; echo terminated >&2; exit 1",
    );
    folder.add("aplay", "echo > $here/tried");
    let feed = Arc::new(Counter::default());
    let _open = folder.open(&feed);
    let problem = "the program for sound has stopped: terminated";
    assert_eq!(feed.problem(), problem);
    assert!(!folder.0.join("tried").exists());
}

#[test]
fn a_game_ends_at_once_although_something_keeps_the_pipe_open() {
    let folder = Folder::new("held");
    // The script ends with it, but not what it has started.
    folder.add("pacat", "echo $$ > $here/process; sleep 10; true");
    let feed = Arc::new(Counter::default());
    let open = folder.open(&feed);
    wait_for("process", || !folder.read("process").is_empty());
    let process = folder.text("process");
    sleep(Duration::from_millis(100));
    let start = Instant::now();
    drop(open);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(!is_there(&process));
    assert!(feed.problem.lock().unwrap().is_none());
}

/// `aplay` does so whenever the computer was too slow.
#[test]
fn a_program_can_complain_as_much_as_it_likes() {
    let folder = Folder::new("complaints");
    // More than a pipe holds.
    let complain = "i=0; while [ $i -lt 3000 ]; do i=$((i + 1))\n\
         echo 'underrun!!! (at least 1.000 ms long)' >&2; done; echo > $here/done\n\
         exec sleep 60";
    folder.add("aplay", complain);
    let feed = Arc::new(Counter::default());
    let _open = folder.open(&feed);
    wait_for("end of the complaints", || folder.0.join("done").exists());
}
