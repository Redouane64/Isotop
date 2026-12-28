// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Feeds damaged maps and packets to everything that reads outside data.
//! `docs/fuzzing.md` says how to run it and how to add a reader.

mod memory;
mod mutate;
mod targets;

pub use mutate::Shape;
pub use targets::TARGETS;

use mutate::{Random, mutate};
use std::fs::{self, File};
use std::io::{Seek, Write};
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// As many targets as run at once: GitHub's machines have this many cores.
const WORKERS: usize = 2;
/// How many accepted inputs are kept, to be damaged further.
const MAX_KEPT: usize = 256;

/// One way in for outside data.
pub struct Target {
    pub name: &'static str,
    /// The functions this exercises, as `tests/readers.rs` names them.
    pub readers: &'static [&'static str],
    pub shape: Shape,
    /// Valid inputs to start from.
    pub seeds: fn() -> Vec<Vec<u8>>,
    pub max_len: usize,
    /// Bytes that may be in use at once while reading one input.
    pub max_memory: usize,
    /// An input that takes longer counts as a hang.
    pub max_time: Duration,
    /// Panics if the reader misbehaves. Returns whether the input was accepted.
    pub run: fn(&[u8]) -> bool,
}

/// Runs every target for this long and returns what went wrong. A hang or too
/// much memory ends the whole process, because neither can be undone.
pub fn run_all(targets: &[&'static Target], each: Duration, seed: u64) -> Vec<String> {
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                while let Some(target) = targets.get(next.fetch_add(1, Relaxed)) {
                    if let Err(failure) = fuzz(target, each, seed) {
                        failures.lock().unwrap().push(failure);
                    }
                }
            });
        }
    });
    failures.into_inner().unwrap()
}

/// Inputs that once broke a target.
pub fn failures_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("failures")
}

fn known_failures(target: &Target) -> Vec<Vec<u8>> {
    let Ok(files) = fs::read_dir(failures_directory().join(target.name)) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = files.map(|f| f.unwrap().path()).collect();
    paths.sort();
    paths.iter().map(|p| fs::read(p).unwrap()).collect()
}

/// The input being read is always on disk, so that even a crash that ends the
/// process, such as a stack overflow, leaves it behind.
struct Current {
    path: PathBuf,
    file: File,
}

/// Where a process leaves the input that broke a target.
pub fn input_path(target: &Target, process: u32) -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    let directory = workspace.unwrap().join("target/fuzzing");
    directory.join(format!("{}-{process}.input", target.name))
}

impl Current {
    fn new(target: &Target) -> Self {
        let path = input_path(target, std::process::id());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = File::create(&path).unwrap();
        Self { path, file }
    }

    fn set(&mut self, input: &[u8]) {
        self.file.rewind().unwrap();
        self.file.write_all(input).unwrap();
        self.file.set_len(input.len() as u64).unwrap();
    }
}

/// Runs all seeds and known failures, then damaged versions of them until the
/// time is up. The same `seed` repeats the same inputs.
pub fn fuzz(target: &'static Target, time: Duration, seed: u64) -> Result<(), String> {
    let mut current = Current::new(target);
    let start = Instant::now();
    let millis = || start.elapsed().as_millis() as u64;
    // When the input being read must be done.
    let deadline = AtomicU64::new(u64::MAX);
    let finished = AtomicBool::new(false);
    /// Also on a panic of this crate itself, which would wait forever otherwise.
    struct Finish<'a>(&'a AtomicBool);
    impl Drop for Finish<'_> {
        fn drop(&mut self) {
            self.0.store(true, Relaxed);
        }
    }
    std::thread::scope(|scope| {
        let finish = Finish(&finished);
        let watchdog = scope.spawn(|| {
            while !finished.load(Relaxed) {
                if millis() > deadline.load(Relaxed) {
                    die(target.name, "reading one input took too long");
                }
                std::thread::park_timeout(Duration::from_millis(200));
            }
        });

        let (mut runs, mut accepted, mut peak) = (0u64, 0u64, 0);
        let mut slowest = Duration::ZERO;
        let mut run = |input: &[u8]| {
            current.set(input);
            let before = Instant::now();
            deadline.store(millis() + target.max_time.as_millis() as u64, Relaxed);
            let (result, memory) = memory::measure(target, || {
                catch_unwind(|| (target.run)(input)).ok()
            });
            deadline.store(u64::MAX, Relaxed);
            slowest = slowest.max(before.elapsed());
            peak = peak.max(memory);
            runs += 1;
            accepted += u64::from(result == Some(true));
            result
        };

        let mut work = || {
            let seeds = (target.seeds)();
            let known = known_failures(target);
            for seed in &seeds {
                match run(seed) {
                    Some(true) => {}
                    Some(false) => return Err("a seed is not valid"),
                    None => return Err("it panicked"),
                }
            }
            for input in &known {
                run(input).ok_or("it panicked")?;
            }
            let fixed = seeds.len() + known.len();
            // Inputs much larger or smaller than the seeds would crowd out the
            // rest: the large ones are slow, and the small ones hold nothing.
            let sizes = || seeds.iter().map(Vec::len);
            let kept_sizes = sizes().min().unwrap_or(0) / 2..=sizes().max().unwrap_or(0) * 4;
            let mut pool = seeds;
            pool.extend(known);
            let mut random = Random(seed);
            while start.elapsed() < time {
                // Without a steady return to the seeds, the inputs drift to
                // simple ones, which survive damage best.
                let from = if random.below(2) == 0 { fixed } else { pool.len() };
                let mut input = mutate(target.shape, &pool[..from], &mut random);
                input.truncate(target.max_len);
                if run(&input).ok_or("it panicked")? && kept_sizes.contains(&input.len()) {
                    if pool.len() < fixed + MAX_KEPT {
                        pool.push(input);
                    } else {
                        pool[fixed + random.below(MAX_KEPT)] = input;
                    }
                }
            }
            Ok(())
        };
        let result = work();
        drop(finish);
        watchdog.thread().unpark();
        println!(
            "{}: {runs} inputs in {:.0?}, {accepted} accepted, at most {} KiB and {slowest:.1?} each",
            target.name,
            start.elapsed(),
            peak.div_ceil(1024),
        );
        result
    })
    .map_err(|why| {
        let path = current.path.display();
        format!("{}: {why}; the input is in {path}", target.name)
    })?;
    let _ = fs::remove_file(&current.path);
    Ok(())
}

/// Ends the process with nothing allocated, and past the tests' own capture of
/// output, which would be lost.
fn die(target: &str, why: &str) -> ! {
    let mut out = std::io::stderr();
    for text in [
        "\n",
        target,
        ": ",
        why,
        "; the input is in target/fuzzing\n",
    ] {
        let _ = out.write_all(text.as_bytes());
    }
    std::process::abort()
}
