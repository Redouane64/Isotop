// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Runs a program without a window, and ends it with all that it started.

use std::fs::File;
use std::io::{self, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::all;
use crate::folder::Folder;

/// Of what a program writes, only the end is kept.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// How often the size of the folder is added up.
const BETWEEN_SIZES: Duration = Duration::from_millis(100);

#[derive(Debug, PartialEq)]
pub enum Ended {
    Itself(ExitStatus),
    Cancelled,
    TimeUp,
    /// Its folder grew too large.
    TooLarge,
}

/// What the program can read.
pub enum Input {
    Nothing,
    /// Nothing either, but it closes only when this program is gone, however that happens.
    /// The other one can wait for that.
    Open,
    Bytes(Vec<u8>),
}

/// Where its standard output goes.
pub enum Output {
    /// Returned together with the errors, of which only the end is kept.
    WithErrors,
    /// All of it goes here. A file in the folder counts for its size.
    File(File),
}

pub struct Limits {
    pub time: Duration,
    /// Of all files in the folder. It is looked at now and then, so they can be a bit
    /// larger for a moment.
    pub folder_bytes: Option<u64>,
    /// For each process on its own. Only Linux keeps to it.
    pub memory_bytes: Option<u64>,
}

/// Returns what the program wrote, too, or only its errors if the rest goes to a file.
/// It starts in `folder`, and keeps its temporary files there.
pub fn run(
    mut command: Command,
    input: Input,
    output: Output,
    folder: &Folder,
    limits: Limits,
    cancel: &AtomicBool,
) -> io::Result<(Ended, String)> {
    command
        .current_dir(folder.path())
        .stdin(match &input {
            Input::Nothing => Stdio::null(),
            Input::Open | Input::Bytes(_) => Stdio::piped(),
        })
        .stdout(match output {
            Output::WithErrors => Stdio::piped(),
            Output::File(file) => file.into(),
        })
        .stderr(Stdio::piped());
    for name in ["TMPDIR", "TEMP", "TMP"] {
        command.env(name, folder.path());
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);

    #[cfg(target_os = "linux")]
    prepare(&mut command, limits.memory_bytes);

    let start = Instant::now();
    let mut running = Running::start(command)?;
    if let Input::Bytes(bytes) = input
        && let Some(mut pipe) = running.0.stdin.take()
    {
        // It may end without reading them all.
        std::thread::spawn(move || pipe.write_all(&bytes));
    }
    let output = Arc::new(Mutex::new(Vec::new()));
    let (sender, closed) = channel();
    if let Some(pipe) = running.0.stdout.take() {
        collect(pipe, output.clone(), sender.clone());
    }
    if let Some(pipe) = running.0.stderr.take() {
        collect(pipe, output.clone(), sender);
    }
    let too_large = || (limits.folder_bytes).is_some_and(|most| folder.size() > most);
    let mut next_size = start;
    let ended = loop {
        if let Some(status) = running.end()? {
            break match too_large() {
                true => Ended::TooLarge,
                false => Ended::Itself(status),
            };
        }
        if cancel.load(Ordering::Relaxed) {
            break Ended::Cancelled;
        }
        if start.elapsed() >= limits.time {
            break Ended::TimeUp;
        }
        if Instant::now() >= next_size {
            if too_large() {
                break Ended::TooLarge;
            }
            next_size = Instant::now() + BETWEEN_SIZES;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    drop(running);
    // Until the pipes are closed. Something that got away could keep them open.
    let _ = closed.recv_timeout(Duration::from_secs(1));
    let output = output.lock().unwrap_or_else(|e| e.into_inner());
    Ok((ended, String::from_utf8_lossy(&output).into_owned()))
}

/// `closed` is dropped at the end.
fn collect(mut pipe: impl Read + Send + 'static, output: Arc<Mutex<Vec<u8>>>, closed: Sender<()>) {
    std::thread::spawn(move || {
        let _closed = closed;
        let mut buffer = [0; 4096];
        while let Ok(count @ 1..) = pipe.read(&mut buffer) {
            let mut output = output.lock().unwrap_or_else(|e| e.into_inner());
            output.extend_from_slice(&buffer[..count]);
            let extra = output.len().saturating_sub(MAX_OUTPUT_BYTES);
            output.drain(..extra);
        }
    });
}

/// A program, and whether it is over. If not, it is ended when this is dropped.
struct Running(Child, bool);

impl Running {
    fn start(mut command: Command) -> io::Result<Self> {
        let mut all = all::lock();
        let program = command.spawn()?;
        all.programs.push(program.id());
        Ok(Self(program, false))
    }

    /// `None` while it runs.
    fn end(&mut self) -> io::Result<Option<ExitStatus>> {
        // Its number can belong to another program once this has seen the end.
        let mut all = all::lock();
        let status = self.0.try_wait()?;
        if status.is_some() {
            self.1 = true;
            all.programs.retain(|program| *program != self.0.id());
        }
        Ok(status)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.1 {
            return;
        }
        let mut all = all::lock();
        end_all(self.0.id());
        // It fails if the program is over, which is as good.
        let _ = self.0.kill();
        let _ = self.0.wait();
        all.programs.retain(|program| *program != self.0.id());
    }
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The program also ends when this one is killed, and has this much memory.
#[cfg(target_os = "linux")]
fn prepare(command: &mut Command, memory_bytes: Option<u64>) {
    let parent = std::process::id();
    let prepare = move || {
        // SAFETY: these only ask the system, and get a value of our own.
        unsafe {
            // It also comes when the thread that started the program ends, but `run` waits.
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            if libc::getppid() as u32 != parent {
                return Err(io::ErrorKind::NotFound.into());
            }
            if let Some(bytes) = memory_bytes {
                let mut limit: libc::rlimit = std::mem::zeroed();
                libc::getrlimit(libc::RLIMIT_AS, &mut limit);
                // The person can have a stricter one.
                limit.rlim_cur = limit.rlim_cur.min(bytes);
                libc::setrlimit(libc::RLIMIT_AS, &limit);
            }
        }
        Ok(())
    };
    // SAFETY: between the two programs, it allocates nothing and takes no lock.
    unsafe { std::os::unix::process::CommandExt::pre_exec(command, prepare) };
}

/// The program and those that it started.
#[cfg(unix)]
pub(crate) fn end_all(program: u32) {
    // SAFETY: it only sends a signal. The program leads a group of its own, and
    // keeps its number because nothing has waited for it yet.
    unsafe { libc::kill(-(program as libc::pid_t), libc::SIGKILL) };
}

#[cfg(windows)]
pub(crate) fn end_all(program: u32) {
    use std::os::windows::process::CommandExt;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let taskkill = std::path::Path::new(&system).join(r"System32\taskkill.exe");
    let _ = Command::new(taskkill)
        .args(["/T", "/F", "/PID", &program.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    fn limits(time: u64, folder_bytes: Option<u64>) -> Limits {
        Limits {
            time: Duration::from_millis(time),
            folder_bytes,
            memory_bytes: None,
        }
    }

    fn shell(script: &str, folder: &Folder, limit: u64, cancel: &AtomicBool) -> (Ended, String) {
        let (input, output) = (Input::Nothing, Output::WithErrors);
        let limits = limits(limit, None);
        run(sh(script), input, output, folder, limits, cancel).unwrap()
    }

    fn is_running(id: &str) -> bool {
        let id: libc::pid_t = id.trim().parse().unwrap();
        // SAFETY: signal 0 only asks whether the program exists.
        unsafe { libc::kill(id, 0) == 0 }
    }

    /// Also a program that the first one started.
    #[test]
    fn everything_ends_when_the_time_is_up() {
        let folder = Folder::new("test").unwrap();
        let start = Instant::now();
        let script = "sleep 60 & echo $!; wait";
        let (ended, child) = shell(script, &folder, 500, &AtomicBool::new(false));
        assert_eq!(ended, Ended::TimeUp);
        assert!(start.elapsed() < Duration::from_secs(10));
        // Whoever takes over orphans can need a moment.
        let gone = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            !is_running(&child)
        });
        assert!(gone, "{child} is still running");
    }

    #[test]
    fn it_can_be_cancelled() {
        let folder = Folder::new("test").unwrap();
        let (ended, _) = shell("sleep 60", &folder, 60_000, &AtomicBool::new(true));
        assert_eq!(ended, Ended::Cancelled);
    }

    #[test]
    fn output_is_limited_and_input_is_closed() {
        let folder = Folder::new("test").unwrap();
        let script = "cat; head -c 300000 /dev/zero | tr '\\0' x; echo; echo end >&2; pwd";
        let (ended, output) = shell(script, &folder, 60_000, &AtomicBool::new(false));
        assert!(matches!(ended, Ended::Itself(status) if status.success()));
        assert_eq!(output.len(), MAX_OUTPUT_BYTES);
        assert!(output.contains("end"));
    }

    #[test]
    fn bytes_go_in_and_come_out_in_a_file() {
        let folder = Folder::new("test").unwrap();
        let path = folder.path().join("output");
        // More than a pipe holds.
        let bytes = vec![7; 1 << 20];
        let (ended, errors) = run(
            sh("cat; echo no >&2; exit 3"),
            Input::Bytes(bytes.clone()),
            Output::File(File::create(&path).unwrap()),
            &folder,
            limits(60_000, None),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(matches!(ended, Ended::Itself(status) if status.code() == Some(3)));
        assert_eq!(errors, "no\n");
        assert!(std::fs::read(path).unwrap() == bytes);
    }

    #[test]
    fn it_ends_when_its_folder_grows_too_large() {
        let folder = Folder::new("test").unwrap();
        let start = Instant::now();
        for script in [
            "mkdir a; head -c 5000 /dev/zero > a/b; sleep 60",
            // Too quick to be seen while it runs.
            "head -c 5000 /dev/zero > c",
        ] {
            let (ended, _) = run(
                sh(script),
                Input::Nothing,
                Output::WithErrors,
                &folder,
                limits(60_000, Some(4999)),
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(ended, Ended::TooLarge);
        }
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn memory_is_limited() {
        let folder = Folder::new("test").unwrap();
        for (memory_bytes, expected) in [(None, "unlimited\n"), (Some(1 << 30), "1048576\n")] {
            let limits = Limits {
                memory_bytes,
                ..limits(60_000, None)
            };
            let (input, output) = (Input::Nothing, Output::WithErrors);
            let cancel = AtomicBool::new(false);
            let (_, said) = run(sh("ulimit -v"), input, output, &folder, limits, &cancel).unwrap();
            // Whoever tests this can have a limit, too.
            assert!(said == expected || memory_bytes.is_none(), "{said}");
        }
    }

    #[test]
    fn the_folder_is_private_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("test").unwrap();
        let path = folder.path().to_owned();
        std::fs::write(path.join("file"), "text").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        drop(folder);
        assert!(!path.exists());
    }
}
