// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets people on Linux hear one sound at a time, through a program that plays sounds.
//!
//! The editor also runs on servers, so it can't need the library for sound. Computers with
//! speakers normally have one of these programs. Nothing starts before a sound is played.

#![cfg(target_os = "linux")]

use audio_api::{Audition, SoundData, Stream};
use modules::{Module, Provides, RegisterError, Registry};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

/// What to try, in this order, and how each plays samples of 16 bits for two ears from its
/// standard input. `pw-cat` is not the first, because before PipeWire 1.4 it can't do so,
/// and some systems have it without using PipeWire for sound.
const PROGRAMS: [(&str, &[&str]); 3] = [
    (
        "pacat",
        &["--playback", "--raw", "--format=s16le", "--channels=2"],
    ),
    (
        "pw-cat",
        &["--playback", "--raw", "--format=s16", "--channels=2", "-"],
    ),
    (
        "aplay",
        &[
            "--quiet",
            "--file-type=raw",
            "--format=S16_LE",
            "--channels=2",
        ],
    ),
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
            provides: &[Provides::Only("audition")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let folders = std::env::split_paths(&path).collect();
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
        let Some(playing) = self.playing.take() else {
            return;
        };
        let mut state = playing.state();
        state.is_stopped = true;
        if let Some(mut child) = state.child.take() {
            // It may have ended by itself. Waiting removes it from the list of processes.
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Audition for Programs {
    fn play(&mut self, stream: Box<dyn Stream>) {
        self.stop();
        let playing = Arc::new(Playing::default());
        self.playing = Some(Arc::clone(&playing));
        // One in the current folder could come from a stranger.
        let folders = self.folders.iter().filter(|folder| folder.is_absolute());
        let folders: Vec<_> = folders.cloned().collect();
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

    /// Returns when the sound has ended or was stopped.
    fn play(&self, folders: &[PathBuf], mut stream: Box<dyn Stream>) -> Result<(), String> {
        SoundData::check_rate(stream.rate()).map_err(|error| error.to_string())?;
        let mut problems = Vec::new();
        for (name, options) in PROGRAMS {
            let mut paths = folders.iter().map(|folder| folder.join(name));
            let Some(path) = paths.find(|path| path.is_file()) else {
                continue;
            };
            match self.play_with(&path, options, &mut *stream) {
                Ok(()) => return Ok(()),
                Err(problem) => problems.push(format!("`{name}` failed: {problem}")),
            }
            // It may be for another sound system than the one that runs here.
            stream.rewind();
        }
        if problems.is_empty() {
            return Err(NO_PROGRAM.into());
        }
        Err(problems.join("; "))
    }

    fn play_with(
        &self,
        path: &Path,
        options: &[&str],
        stream: &mut dyn Stream,
    ) -> Result<(), String> {
        let mut command = Command::new(path);
        command.args(options);
        command.arg(format!("--rate={}", stream.rate()));
        command.stdin(Stdio::piped()).stdout(Stdio::null());
        command.stderr(Stdio::piped());
        let mut state = self.state();
        if state.is_stopped {
            return Ok(());
        }
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let (input, errors) = (child.stdin.take(), child.stderr.take());
        state.child = Some(child);
        drop(state);

        let has_all = input.is_some_and(|input| feed(input, stream).is_ok());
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
        let mut said = [0; 1024];
        // Once is enough for the first line, and what it left running can't hold this up.
        let length = errors.and_then(|mut errors| errors.read(&mut said).ok());
        let said = String::from_utf8_lossy(&said[..length.unwrap_or(0)]);
        let first = said.lines().next().map(str::to_owned);
        Err(first.unwrap_or_else(|| format!("it ended too early, with {status}")))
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
