// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The second process, which waits until the first one ends and writes the report if that
//! was a crash. It learns everything through its standard input, which the system closes
//! however the first one ends.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use crate::crash::{self, Part};
use crate::{CRASH, HISTORY_LINES, save_report};

/// The first argument of the second process.
const ARGUMENT: &str = "--watch-for-crashes";
/// How long a crashed program may take to tell about it. Then it hangs, and is ended.
const MOST_TELLING: Duration = Duration::from_secs(10);
/// Bytes of one part, and how many of them. A crashed program can send nonsense.
const MAX_PART: u32 = 1 << 20;
const MAX_PARTS: usize = 1000;

static IS_SERVED: AtomicBool = AtomicBool::new(false);

/// Has to be the first thing in `main`. If this returns a code, the process was the one
/// that watches another, and has to end with it. Without this, crashes outside of Rust
/// leave no report.
pub fn serve() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|first| first != ARGUMENT) {
        IS_SERVED.store(true, Ordering::Relaxed);
        return None;
    }
    let Some(watched) = Watched::from_arguments(args) else {
        return Some(ExitCode::FAILURE);
    };
    watched.watch();
    Some(ExitCode::SUCCESS)
}

/// The program that is watched.
struct Watched {
    directory: PathBuf,
    log: PathBuf,
    program: String,
    version: String,
    process: u32,
}

impl Watched {
    /// Starts the second process, and returns how to write to it. `None` if nothing in this
    /// program would answer there.
    fn start(&self) -> io::Result<Option<fs::File>> {
        if !IS_SERVED.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let program = std::env::current_exe()?;
        // Otherwise nobody could remove the current folder meanwhile.
        let folder = program.ancestors().last().unwrap_or(&program);
        let mut command = Command::new(&program);
        command.arg(ARGUMENT).args([&self.directory, &self.log]);
        command.args([&self.program, &self.version, &self.process.to_string()]);
        command.current_dir(folder).stdin(Stdio::piped());
        // It says on standard error where the report is, as the program does after a panic.
        command.stdout(Stdio::null());
        crash::detach(&mut command);
        let mut child = command.spawn()?;
        Ok(child.stdin.take().map(crash::into_file))
    }

    fn from_arguments(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        let (directory, log) = (args.next()?.into(), args.next()?.into());
        let mut text = || args.next()?.into_string().ok();
        Some(Self {
            directory,
            log,
            program: text()?,
            version: text()?,
            process: text()?.parse().ok()?,
        })
    }

    fn watch(&self) {
        let process = crash::Process::open(self.process);
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let mut input = io::stdin().lock();
            while let Ok(Some(part)) = read_part(&mut input) {
                if sender.send(part).is_err() {
                    return;
                }
            }
        });
        let mut told = Told::default();
        if told.collect(&receiver) {
            process.end();
        }
        if told.what.is_empty() {
            let Some(what) = process.crash() else {
                return;
            };
            told.what = what;
        }
        let report = self.report(&told);
        match save_report(&self.directory, &self.program, CRASH, "txt", &report) {
            Ok(path) => eprintln!("A crash report was saved to {}", path.display()),
            Err(error) => eprintln!(
                "The crash report could not be saved to {}: {error}",
                self.directory.display()
            ),
        }
    }

    fn report(&self, told: &Told) -> String {
        let (program, version) = (&self.program, &self.version);
        let mut report = format!("{}{}\n", crate::head(program, version), told.facts);
        let _ = write!(report, "{}\n\nCalls, the last one first:\n", told.what);
        let mut number = 0;
        for same in told.calls.chunk_by(|a, b| a == b) {
            let _ = writeln!(report, "{number:4}: {}", same[0].describe());
            number += same.len();
            if let more @ 1.. = same.len() - 1 {
                let _ = writeln!(report, "      the same again, {more} times");
            }
        }
        report += "\nLast messages:\n";
        report += &match told.messages.is_empty() {
            // The program could not tell, but each message is in the log at once.
            true => last_lines(&self.log).unwrap_or_default().into(),
            false => Cow::from(&told.messages),
        };
        report
    }
}

/// Starts to watch this program, if that is possible.
pub fn start(directory: &Path, log: &Path, program: &str, version: &str) -> Option<fs::File> {
    let watched = Watched {
        directory: directory.into(),
        log: log.into(),
        program: program.into(),
        version: version.into(),
        process: std::process::id(),
    };
    watched.start().unwrap_or_else(|error| {
        tracing::warn!(%error, "crashes outside of Rust will leave no report");
        None
    })
}

/// What the crashed program has told.
#[derive(Default)]
struct Told {
    what: String,
    facts: String,
    calls: Vec<Call>,
    messages: String,
}

#[derive(PartialEq)]
enum Call {
    /// Where in this program, counted from its beginning.
    Own(usize),
    Other(String),
}

impl Told {
    /// Waits until the program has told everything or has ended. Returns whether it hangs.
    fn collect(&mut self, parts: &Receiver<(u8, Vec<u8>)>) -> bool {
        // Most programs just end.
        let Ok(mut part) = parts.recv() else {
            return false;
        };
        let end = Instant::now() + MOST_TELLING;
        for _ in 0..MAX_PARTS {
            if part.0 == Part::End as u8 {
                return false;
            }
            self.add(part);
            part = match parts.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(next) => next,
                Err(RecvTimeoutError::Disconnected) => return false,
                Err(RecvTimeoutError::Timeout) => return true,
            };
        }
        true
    }

    fn add(&mut self, (kind, bytes): (u8, Vec<u8>)) {
        let text = || String::from_utf8_lossy(&bytes);
        if kind == Part::What as u8 {
            self.what = text().into();
        } else if kind == Part::Fact as u8 {
            self.facts += &text();
            self.facts.push('\n');
        } else if kind == Part::OwnCall as u8 {
            let place = <[u8; 8]>::try_from(&*bytes).unwrap_or_default();
            self.calls
                .push(Call::Own(u64::from_le_bytes(place) as usize));
        } else if kind == Part::OtherCall as u8 {
            self.calls.push(Call::Other(text().into()));
        } else if kind == Part::Message as u8 {
            self.messages += &text();
        }
    }
}

impl Call {
    fn describe(&self) -> String {
        let place = match self {
            Self::Own(place) => *place,
            Self::Other(text) => return text.clone(),
        };
        // This is the same program, only at another place in memory.
        // `resolve` expects where a call returns to, and looks at the byte before that.
        let here = crash::own_start().wrapping_add(place).wrapping_add(1);
        let mut names = Vec::new();
        backtrace::resolve(here as *mut _, |symbol| {
            let Some(name) = symbol.name() else {
                return;
            };
            let file = symbol.filename().and_then(Path::file_name);
            let line = file.zip(symbol.lineno());
            names.push(match line {
                Some((file, line)) => format!("{name:#} ({}:{line})", file.display()),
                None => format!("{name:#}"),
            });
        });
        let program = std::env::current_exe().unwrap_or_default();
        let program = program.file_name().unwrap_or(OsStr::new("this program"));
        let place = format!("{} + {place:#x}", program.display());
        match names.is_empty() {
            true => place,
            // Functions that became a part of others share their place.
            false => format!("{place} {}", names.join(", in ")),
        }
    }
}

fn read_part(input: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0; 5];
    input.read_exact(&mut head)?;
    let [kind, size @ ..] = head;
    let size = u32::from_le_bytes(size);
    if size > MAX_PART {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    // What arrived before the program broke off is better than nothing.
    input.take(size.into()).read_to_end(&mut bytes)?;
    Ok(Some((kind, bytes)))
}

fn last_lines(file: &Path) -> io::Result<String> {
    let text = String::from_utf8_lossy(&fs::read(file)?).into_owned();
    let lines: Vec<_> = text.split_inclusive('\n').collect();
    Ok(lines[lines.len().saturating_sub(HISTORY_LINES)..].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonsense_is_only_a_short_report() {
        let mut input = &[
            b'?',
            1,
            0,
            0,
            0,
            7,
            Part::What as u8,
            9,
            0,
            0,
            0,
            b'a',
            0xff,
        ][..];
        let (sender, receiver) = channel();
        while let Ok(Some(part)) = read_part(&mut input) {
            sender.send(part).unwrap();
        }
        drop(sender);
        let mut told = Told::default();
        assert!(!told.collect(&receiver));
        assert_eq!(told.what, "a\u{fffd}");
        assert!(told.calls.is_empty());
        let mut huge = &[Part::What as u8, 255, 255, 255, 255, 1][..];
        assert!(read_part(&mut huge).unwrap().is_none());
    }
}
