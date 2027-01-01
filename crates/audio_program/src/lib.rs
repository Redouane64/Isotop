// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays sound on Linux through a program that is made for it: all that a mixer calculates,
//! and single sounds that someone wants to hear.
//!
//! The editor also runs on servers, so it can't need the library for sound. Computers with
//! speakers normally have one of these programs. Nothing starts before there is something
//! to play.

#![cfg(target_os = "linux")]

mod speakers;

pub use speakers::speakers;

use audio_api::{Audition, SoundData, Stream};
use modules::{Module, Provides, RegisterError, Registry};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

struct Program {
    name: &'static str,
    /// To play samples of 16 bits for two ears from its standard input.
    options: &'static [&'static str],
    /// To keep only about 50 ms waiting in the sound system. Otherwise it can be seconds.
    soon: &'static str,
}

/// What to try, in this order. `pw-cat` is not the first, because before PipeWire 1.4 it
/// can't play from its standard input, and some systems have it without using PipeWire for
/// sound.
const PROGRAMS: [Program; 3] = [
    Program {
        name: "pacat",
        options: &["--playback", "--raw", "--format=s16le", "--channels=2"],
        soon: "--latency-msec=50",
    },
    Program {
        name: "pw-cat",
        options: &["--playback", "--raw", "--format=s16", "--channels=2", "-"],
        soon: "--latency=50ms",
    },
    Program {
        name: "aplay",
        options: &[
            "--quiet",
            "--file-type=raw",
            "--format=S16_LE",
            "--channels=2",
        ],
        // Microseconds.
        soon: "--buffer-time=50000",
    },
];

const NO_PROGRAM: &str = "there is no program that plays sounds; install `pacat` (package \
     pulseaudio-utils), `pw-cat` (pipewire-bin or pipewire-utils) or `aplay` (alsa-utils)";

/// How often to look whether a program has ended.
const CHECK: Duration = Duration::from_millis(20);

pub struct ProgramModule;

impl Module for ProgramModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "audio_program",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("speakers"), Provides::Only("audition")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let folders: Vec<_> = std::env::split_paths(&path).collect();
        registry.provide(speakers(folders.clone()))?;
        registry.provide::<Box<dyn Audition>>(Box::new(Programs::new(folders)))
    }
}

pub struct Programs {
    folders: Vec<PathBuf>,
    playing: Option<Arc<Playing>>,
}

impl Programs {
    /// `folders` is where to look for the programs.
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self {
            folders,
            playing: None,
        }
    }

    fn stop(&mut self) {
        if let Some(playing) = self.playing.take() {
            playing.stop();
        }
    }
}

impl Audition for Programs {
    fn play(&mut self, stream: Box<dyn Stream>) {
        self.stop();
        let playing = Arc::new(Playing::default());
        self.playing = Some(Arc::clone(&playing));
        let folders = self.folders.clone();
        let theirs = Arc::clone(&playing);
        let work = move || {
            let problem = theirs.play(&folders, stream).err();
            theirs.state().problem = problem;
        };
        let thread = thread::Builder::new().name("audition".into()).spawn(work);
        if let Err(error) = thread {
            playing.state().problem = Some(error.to_string());
        }
    }

    fn problem(&self) -> Option<String> {
        self.playing.as_ref()?.state().problem.clone()
    }
}

impl Drop for Programs {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Default)]
struct Playing(Mutex<State>);

#[derive(Default)]
struct State {
    is_stopped: bool,
    child: Option<Child>,
    problem: Option<String>,
}

impl Playing {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the program, and starts no other.
    fn stop(&self) {
        let mut state = self.state();
        state.is_stopped = true;
        if let Some(mut child) = state.child.take() {
            // It may have ended by itself. Waiting removes it from the list of processes.
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Returns when the sound has ended or was stopped.
    fn play(&self, folders: &[PathBuf], mut stream: Box<dyn Stream>) -> Result<(), String> {
        let rate = stream.rate();
        SoundData::check_rate(rate).map_err(|error| error.to_string())?;
        try_each(folders, |program, path| {
            let feed = |input, _: &mut Errors| feed(input, &mut *stream);
            let result = self.play_with(path, program.options, rate, feed);
            if result.is_err() {
                // It may be for another sound system than the one that runs here.
                stream.rewind();
            }
            result
        })
    }

    /// Returns when the program has played all that `feed` gave it, or was stopped.
    fn play_with(
        &self,
        path: &Path,
        options: &[&str],
        rate: u32,
        feed: impl FnOnce(ChildStdin, &mut Errors) -> std::io::Result<()>,
    ) -> Result<(), String> {
        let mut command = Command::new(path);
        command.args(options);
        command.arg(format!("--rate={rate}"));
        command.stdin(Stdio::piped()).stdout(Stdio::null());
        command.stderr(Stdio::piped());
        let mut state = self.state();
        if state.is_stopped {
            return Ok(());
        }
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let input = child.stdin.take();
        let mut errors = Errors {
            from: child.stderr.take(),
            said: Vec::new(),
        };
        state.child = Some(child);
        drop(state);

        let has_all = input.is_some_and(|input| feed(input, &mut errors).is_ok());
        let status = loop {
            let mut state = self.state();
            let Some(child) = &mut state.child else {
                // It was stopped.
                return Ok(());
            };
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                state.child = None;
                break status;
            }
            drop(state);
            thread::sleep(CHECK);
        };
        if has_all && status.success() {
            return Ok(());
        }
        // Its last words are there already. What it left running can't hold this up.
        errors.wait(None, Duration::ZERO);
        let said = String::from_utf8_lossy(&errors.said);
        let first = said.lines().next().map(str::to_owned);
        Err(first.unwrap_or_else(|| format!("it ended too early, with {status}")))
    }
}

/// Plays with the first program for which `play` does not fail. An error has the problems of
/// all of them.
fn try_each(
    folders: &[PathBuf],
    mut play: impl FnMut(&Program, &Path) -> Result<(), String>,
) -> Result<(), String> {
    let mut problems = Vec::new();
    for program in &PROGRAMS {
        let name = program.name;
        // One in the current folder could come from a stranger.
        let folders = folders.iter().filter(|folder| folder.is_absolute());
        let mut paths = folders.map(|folder| folder.join(name));
        let Some(path) = paths.find(|path| path.is_file()) else {
            continue;
        };
        match play(program, &path) {
            Ok(()) => return Ok(()),
            Err(problem) => problems.push(format!("`{name}` failed: {problem}")),
        }
    }
    if problems.is_empty() {
        return Err(NO_PROGRAM.into());
    }
    Err(problems.join("; "))
}

/// What a program writes about its problems.
struct Errors {
    /// `None` once it is closed.
    from: Option<ChildStderr>,
    /// Only the beginning.
    said: Vec<u8>,
}

impl Errors {
    /// Waits until `input` takes more or the program says something, and reads that.
    fn wait(&mut self, input: Option<&ChildStdin>, most: Duration) {
        let mut waits = Vec::new();
        waits.extend(self.from.as_ref().map(|e| PollFd::new(e, PollFlags::IN)));
        waits.extend(input.map(|input| PollFd::new(input, PollFlags::OUT)));
        let most = Timespec::try_from(most).ok();
        // A signal can end it early, and then the caller comes back.
        let is_ready = poll(&mut waits, most.as_ref()).is_ok_and(|count| count > 0);
        let has_said = self.from.is_some() && is_ready && !waits[0].revents().is_empty();
        if has_said && let Some(from) = &mut self.from {
            let mut part = [0; 1024];
            let length = from.read(&mut part).unwrap_or(0);
            if length == 0 {
                self.from = None;
            }
            let room = part.len() - self.said.len();
            self.said.extend(&part[..length.min(room)]);
        }
    }
}

/// Fails if the program ends before the sound. It takes the samples about as fast as it plays
/// them, so this waits most of the time.
fn feed(mut input: impl Write, stream: &mut dyn Stream) -> std::io::Result<()> {
    let mut samples = Vec::new();
    loop {
        samples.clear();
        stream.read(&mut samples);
        if samples.is_empty() {
            return Ok(());
        }
        let bytes = samples.as_flattened().iter().flat_map(|s| s.to_le_bytes());
        input.write_all(&bytes.collect::<Vec<_>>())?;
    }
}
