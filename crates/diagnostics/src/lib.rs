// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Logging and crash reports for every program: editor, game and server.
//!
//! Modules only write `tracing` events (`tracing::info!` and friends). A program
//! calls [`init`] once, which sends those events to the console, to a file with
//! one JSON object per line, and to a short in-memory history that goes into the
//! report if the program crashes.
//!
//! Crashes outside of Rust, such as in the driver of the graphics card, can only be
//! reported from another process, because nothing in the crashed one can be trusted. The
//! same program runs once more for this, if its `main` calls [`serve`] first.

mod crash;
mod messages;
mod opening;
mod watch;

pub use messages::{Message, Messages};
pub use opening::open_folder;
pub use watch::serve;

use std::backtrace::Backtrace;
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing_subscriber::{EnvFilter, Layer, fmt, prelude::*};

const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_FILES_PER_KIND: usize = 10;
const HISTORY_LINES: usize = 200;
/// Overrides `Config::console`, for example `debug` or `render_gl=trace,info`.
const CONSOLE_VARIABLE: &str = "ISOTOPE_LOG";
/// Names the folder for logs and crash reports. Empty counts as not set.
const FOLDER_VARIABLE: &str = "ISOTOPE_LOG_FOLDER";
const FOLDER: &str = "logs";
/// A part of the names of crash reports.
const CRASH: &str = "crash";
/// The end of the name of the file that says which crash report people know about.
const TOLD: &str = "told-crash";

static CRASH_REPORT: Mutex<Option<PathBuf>> = Mutex::new(None);

pub struct Config {
    pub program: &'static str,
    pub version: &'static str,
    /// Where this person's files belong. The log goes into its folder `logs`, unless the
    /// person chose another. `None` if the system does not say.
    pub user_folder: Option<PathBuf>,
    /// The least important level shown in the console, such as `info`.
    pub console: &'static str,
}

/// A handle for the running program's log.
#[derive(Clone)]
pub struct Diagnostics {
    program: &'static str,
    directory: PathBuf,
    log_path: PathBuf,
    facts: Arc<Mutex<BTreeMap<String, String>>>,
    messages: Messages,
}

impl Diagnostics {
    pub fn log_path(&self) -> &Path {
        &self.log_path
    }

    /// Records something a crash report should mention, such as the graphics
    /// card or the current map. Never pass personal data: players share reports.
    pub fn set_fact(&self, name: &str, value: impl Into<String>) {
        lock(&self.facts).insert(name.into(), value.into());
    }

    /// For whoever shows them while the program runs.
    pub fn messages(&self) -> Messages {
        self.messages.clone()
    }

    /// Writes a report beside the logs, and returns where. The oldest ones of its kind go.
    /// `kind` is a part of its name, such as `performance`, and so is `ending`.
    pub fn save_report(&self, kind: &str, ending: &str, text: &str) -> io::Result<PathBuf> {
        save_report(&self.directory, self.program, kind, ending, text)
    }

    /// Where the logs and reports are.
    pub fn folder(&self) -> &Path {
        &self.directory
    }

    /// The crash reports of this program that are still there, the newest first.
    pub fn crash_reports(&self) -> io::Result<Vec<PathBuf>> {
        let mut reports = files(&self.directory, &format!("{}-{CRASH}-", self.program))?;
        reports.reverse();
        Ok(reports)
    }

    /// The newest crash report, if this has not returned it before, in this run or an
    /// earlier one. For telling the person about it once, when the program starts.
    pub fn take_untold_crash(&self) -> Option<PathBuf> {
        let report = self.crash_reports().ok()?.into_iter().next()?;
        let name = report.file_name()?.to_str()?;
        let told = self.directory.join(format!("{}-{TOLD}", self.program));
        if fs::read_to_string(&told).is_ok_and(|old| old == name) {
            return None;
        }
        let _ = fs::remove_file(&told);
        if let Err(error) = write_new(&told, name) {
            tracing::warn!(%error, "the next start will tell about this crash again");
        }
        Some(report)
    }
}

/// The newest crash report of this run, if there is one.
pub fn crash_report() -> Option<PathBuf> {
    lock(&CRASH_REPORT).clone()
}

/// A panic elsewhere must not stop us from logging it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Stops writing at a size limit, so a message in a loop cannot fill the disk.
struct CappedFile {
    file: File,
    left: u64,
}

impl CappedFile {
    fn write_line(&mut self, line: &[u8]) -> io::Result<()> {
        let size = line.len() as u64;
        if self.left == 0 {
            return Ok(());
        }
        if size > self.left {
            self.left = 0;
            return self
                .file
                .write_all(b"{\"message\":\"log size limit reached\"}\n");
        }
        self.left -= size;
        self.file.write_all(line)
    }
}

/// `fmt` layers hand each formatted event over in one `write_all`.
#[derive(Clone)]
struct FileWriter(Arc<Mutex<CappedFile>>);

impl Write for FileWriter {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        lock(&self.0).write_line(line).map(|()| line.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Default)]
struct History(Arc<Mutex<VecDeque<String>>>);

impl Write for History {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let mut lines = lock(&self.0);
        if lines.len() == HISTORY_LINES {
            lines.pop_front();
        }
        lines.push_back(String::from_utf8_lossy(line).into_owned());
        Ok(line.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Those whose names begin like this, the oldest first.
fn files(directory: &Path, prefix: &str) -> io::Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = fs::read_dir(directory)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix))
        })
        .collect();
    // Names contain the start time, so they sort by age.
    files.sort();
    Ok(files)
}

/// Leaves room for one more file by deleting this program's oldest ones.
fn remove_old(directory: &Path, prefix: &str) -> io::Result<()> {
    let files = files(directory, prefix)?;
    let extra = (files.len() + 1).saturating_sub(MAX_FILES_PER_KIND);
    for file in files.iter().take(extra) {
        // What stays goes at the next start. Another program may be removing the same file
        // right now, or still use it, and Windows then denies access. Neither may keep this
        // one from starting.
        let _ = fs::remove_file(file);
    }
    Ok(())
}

fn stamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{:013}-{}", now.as_millis(), std::process::id())
}

fn choose_folder(user_folder: Option<PathBuf>) -> io::Result<PathBuf> {
    let chosen = std::env::var_os(FOLDER_VARIABLE).filter(|folder| !folder.is_empty());
    let known = chosen
        .map(PathBuf::from)
        .or_else(|| Some(user_folder?.join(FOLDER)));
    // Whole, because messages show it.
    let folder = std::path::absolute(known.as_deref().unwrap_or(FOLDER.as_ref()))?;
    // The current folder can be a project from a stranger.
    if known.is_none() && folder.is_symlink() {
        return Err(io::Error::other(format!(
            "the log can't be written to {}, because that is a link. Set {FOLDER_VARIABLE} to \
             the folder to use",
            folder.display()
        )));
    }
    Ok(folder)
}

fn create_log(directory: &Path, prefix: &str) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(directory)?;
    remove_old(directory, prefix)?;
    let path = directory.join(format!("{prefix}{}.jsonl", stamp()));
    let file = File::create_new(&path)?;
    Ok((path, file))
}

/// Unlike `fs::write`, this never replaces a file or follows a link.
fn write_new(path: &Path, text: &str) -> io::Result<()> {
    File::create_new(path)?.write_all(text.as_bytes())
}

fn save_report(
    directory: &Path,
    program: &str,
    kind: &str,
    ending: &str,
    text: &str,
) -> io::Result<PathBuf> {
    let prefix = format!("{program}-{kind}-");
    remove_old(directory, &prefix)?;
    let path = directory.join(format!("{prefix}{}.{ending}", stamp()));
    write_new(&path, text)?;
    Ok(path)
}

/// The beginning of a crash report.
fn head(program: &str, version: &str) -> String {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    format!("{program} {version} crashed\nsystem: {os} {arch}\n")
}

/// Call once, in the thread of `main`, before anything that is worth a message.
pub fn init(config: Config) -> io::Result<Diagnostics> {
    let Config {
        program,
        version,
        user_folder,
        console,
    } = config;
    let directory = choose_folder(user_folder)?;
    let created = create_log(&directory, &format!("{program}-log-"));
    let (log_path, file) = created.map_err(|error| {
        io::Error::other(format!(
            "the log can't be written to {}: {error}. Set {FOLDER_VARIABLE} to use another folder",
            directory.display()
        ))
    })?;
    let file = CappedFile {
        file,
        left: MAX_FILE_BYTES,
    };
    let file = FileWriter(Arc::new(Mutex::new(file)));
    let history = History::default();

    let console = EnvFilter::try_from_env(CONSOLE_VARIABLE).unwrap_or_else(|_| console.into());
    let recent = history.clone();
    let messages = Messages::default();
    tracing_subscriber::registry()
        .with(
            fmt::layer()
                .with_ansi(io::stderr().is_terminal())
                .with_writer(io::stderr)
                .with_filter(console),
        )
        .with(
            fmt::layer()
                .json()
                .flatten_event(true)
                .with_writer(move || file.clone())
                .with_filter(EnvFilter::new("debug")),
        )
        .with(
            fmt::layer()
                .with_ansi(false)
                .with_writer(move || recent.clone())
                .with_filter(EnvFilter::new("debug")),
        )
        .with(messages.clone().with_filter(EnvFilter::new("debug")))
        .try_init()
        .map_err(io::Error::other)?;

    let diagnostics = Diagnostics {
        program,
        directory: directory.clone(),
        log_path,
        facts: Arc::default(),
        messages,
    };
    if let Some(to) = watch::start(&directory, &diagnostics.log_path, program, version) {
        crash::tell(to, diagnostics.facts.clone(), history.0.clone());
    }
    let facts = diagnostics.facts.clone();
    std::panic::set_hook(Box::new(move |panic| {
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_owned();
        tracing::error!(thread, "crashed: {panic}");
        let mut report = head(program, version) + &format!("thread: {thread}\n");
        for (name, value) in lock(&facts).iter() {
            report += &format!("{name}: {value}\n");
        }
        report += &format!(
            "\n{panic}\n\n{}\n\nLast messages:\n",
            Backtrace::force_capture()
        );
        report.extend(lock(&history.0).iter().map(String::as_str));

        match save_report(&directory, program, CRASH, "txt", &report) {
            Ok(path) => {
                eprintln!("A crash report was saved to {}", path.display());
                *lock(&CRASH_REPORT) = Some(path);
            }
            Err(e) => eprintln!(
                "The crash report could not be saved to {}: {e}",
                directory.display()
            ),
        }
    }));
    tracing::info!(program, version, os = std::env::consts::OS, "started");
    Ok(diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("isotope-{name}-{}", stamp()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_full_log_stops_growing() {
        let dir = folder("cap");
        let path = dir.join("log");
        let mut log = CappedFile {
            file: File::create(&path).unwrap(),
            left: 25,
        };
        for _ in 0..100 {
            log.write_line(b"0123456789").unwrap();
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("01234567890123456789{"));
        assert_eq!(text.matches("log size limit reached").count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_this_programs_oldest_files_are_removed() {
        let dir = folder("old");
        for i in 10..30 {
            File::create(dir.join(format!("game-log-{i}"))).unwrap();
        }
        File::create(dir.join("save-game")).unwrap();
        remove_old(&dir, "game-log-").unwrap();
        assert!(dir.join("save-game").exists());
        assert!(!dir.join("game-log-20").exists());
        assert!(dir.join("game-log-21").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), MAX_FILES_PER_KIND);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_newest_reports_stay() {
        let dir = folder("reports");
        for i in 0..20 {
            File::create(dir.join(format!("game-performance-{i:013}.json"))).unwrap();
        }
        let path = save_report(&dir, "game", "performance", "json", "{}").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        assert_eq!(path.parent(), Some(&*dir));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), MAX_FILES_PER_KIND);
        fs::remove_dir_all(dir).unwrap();
    }

    /// The editor starts a game for each player at the same moment.
    #[test]
    fn programs_that_start_together_remove_the_same_files() {
        let dir = folder("together");
        for _ in 0..20 {
            for i in 100..300 {
                File::create(dir.join(format!("game-log-{i}"))).unwrap();
            }
            let start = std::sync::Barrier::new(4);
            std::thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(|| {
                        start.wait();
                        remove_old(&dir, "game-log-").unwrap();
                    });
                }
            });
            let left = fs::read_dir(&dir).unwrap().count();
            assert_eq!(left, MAX_FILES_PER_KIND - 1);
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
