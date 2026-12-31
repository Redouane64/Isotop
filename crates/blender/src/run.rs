// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Runs a program without a window, and ends it with all that it started.

use std::io::{self, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::folder::Folder;

/// Of what a program writes, only the end is kept.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;

#[derive(Debug, PartialEq)]
pub enum Ended {
    Itself,
    Cancelled,
    TimeUp,
}

/// What the program can read.
pub enum Input {
    Nothing,
    /// Nothing either, but it closes only when this program is gone, however that happens.
    /// The other one can wait for that.
    Open,
}

/// Returns what the program wrote, too. It keeps its own files in `folder`.
pub fn run(
    mut command: Command,
    input: Input,
    folder: &Folder,
    limit: Duration,
    cancel: &AtomicBool,
) -> io::Result<(Ended, String)> {
    command
        .current_dir(folder.path())
        .stdin(match input {
            Input::Nothing => Stdio::null(),
            Input::Open => Stdio::piped(),
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in ["TMPDIR", "TEMP", "TMP"] {
        command.env(name, folder.path());
    }
    // Otherwise, Blender runs the scripts that a person installed.
    for name in ["RESOURCES", "CONFIG", "SCRIPTS", "EXTENSIONS", "DATAFILES"] {
        command.env(format!("BLENDER_USER_{name}"), folder.path());
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);

    let start = Instant::now();
    let mut running = Running(command.spawn()?, false);
    let output = Arc::new(Mutex::new(Vec::new()));
    let (sender, closed) = channel();
    if let Some(pipe) = running.0.stdout.take() {
        collect(pipe, output.clone(), sender.clone());
    }
    if let Some(pipe) = running.0.stderr.take() {
        collect(pipe, output.clone(), sender);
    }
    let ended = loop {
        if running.0.try_wait()?.is_some() {
            running.1 = true;
            break Ended::Itself;
        }
        if cancel.load(Ordering::Relaxed) {
            break Ended::Cancelled;
        }
        if start.elapsed() >= limit {
            break Ended::TimeUp;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    drop(running);
    // Until both pipes are closed. Something that got away could keep them open.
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

impl Drop for Running {
    fn drop(&mut self) {
        if self.1 {
            return;
        }
        end_all(&self.0);
        // It fails if the program is over, which is as good.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The program and those that it started.
#[cfg(unix)]
fn end_all(program: &Child) {
    // SAFETY: it only sends a signal. The program leads a group of its own, and
    // keeps its number because nothing has waited for it yet.
    unsafe { libc::kill(-(program.id() as libc::pid_t), libc::SIGKILL) };
}

#[cfg(windows)]
fn end_all(program: &Child) {
    use std::os::windows::process::CommandExt;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let taskkill = std::path::Path::new(&system).join(r"System32\taskkill.exe");
    let _ = Command::new(taskkill)
        .args(["/T", "/F", "/PID", &program.id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str, folder: &Folder, limit: u64, cancel: &AtomicBool) -> (Ended, String) {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        let limit = Duration::from_millis(limit);
        run(command, Input::Nothing, folder, limit, cancel).unwrap()
    }

    fn is_running(id: &str) -> bool {
        let id: libc::pid_t = id.trim().parse().unwrap();
        // SAFETY: signal 0 only asks whether the program exists.
        unsafe { libc::kill(id, 0) == 0 }
    }

    /// Also a program that the first one started.
    #[test]
    fn everything_ends_when_the_time_is_up() {
        let folder = Folder::new().unwrap();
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
        let folder = Folder::new().unwrap();
        let (ended, _) = shell("sleep 60", &folder, 60_000, &AtomicBool::new(true));
        assert_eq!(ended, Ended::Cancelled);
    }

    #[test]
    fn output_is_limited_and_input_is_closed() {
        let folder = Folder::new().unwrap();
        let script = "cat; head -c 300000 /dev/zero | tr '\\0' x; echo; echo end >&2; pwd";
        let (ended, output) = shell(script, &folder, 60_000, &AtomicBool::new(false));
        assert_eq!(ended, Ended::Itself);
        assert_eq!(output.len(), MAX_OUTPUT_BYTES);
        assert!(output.contains("end"));
    }

    #[test]
    fn the_folder_is_private_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new().unwrap();
        let path = folder.path().to_owned();
        std::fs::write(path.join("file"), "text").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        drop(folder);
        assert!(!path.exists());
    }
}
