// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Where the system looks for libraries, which some Linux systems need to start a program.
const LIBRARIES: &str = "LD_LIBRARY_PATH";

pub fn this_program() -> io::Result<PathBuf> {
    // This works even after an update has replaced the file.
    if cfg!(target_os = "linux") {
        return Ok("/proc/self/exe".into());
    }
    std::env::current_exe()
}

pub struct Child(std::process::Child);

impl Child {
    /// Also returns how to write to it, and how to read from it.
    pub fn start(program: &Path, argument: &str) -> io::Result<(Self, File, File)> {
        let mut command = Command::new(program);
        // What is in the environment is none of its business.
        command.arg(argument).env_clear().current_dir("/");
        if let Some(folders) = std::env::var_os(LIBRARIES) {
            command.env(LIBRARIES, folders);
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.stderr(Stdio::null()).spawn()?;
        let (to, from) = child.stdin.take().zip(child.stdout.take()).ok_or_else(|| {
            io::Error::other("the system gave no way to talk to the other process")
        })?;
        let (to, from) = (OwnedFd::from(to).into(), OwnedFd::from(from).into());
        Ok((Self(child), to, from))
    }

    /// Ends it at once, if it still runs.
    pub fn end(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }

    /// How long it has calculated, with all its threads.
    #[cfg(not(target_os = "macos"))]
    pub fn worked(&self) -> Option<Duration> {
        let mut clock = 0;
        // SAFETY: zeros are a valid time, and the system writes only to these two.
        unsafe {
            let mut time: libc::timespec = std::mem::zeroed();
            let id = self.0.id() as libc::pid_t;
            let is_known = libc::clock_getcpuclockid(id, &mut clock) == 0
                && libc::clock_gettime(clock, &mut time) == 0;
            is_known.then(|| Duration::new(time.tv_sec as u64, time.tv_nsec as u32))
        }
    }

    #[cfg(target_os = "macos")]
    pub fn worked(&self) -> Option<Duration> {
        super::macos::worked(self.0.id())
    }

    /// Linux has a limit of its own for this.
    #[cfg(not(target_os = "macos"))]
    pub fn is_too_large(&self) -> bool {
        false
    }

    /// macOS has no limit that it keeps to.
    #[cfg(target_os = "macos")]
    pub fn is_too_large(&self) -> bool {
        super::macos::memory(self.0.id()).is_some_and(|bytes| bytes > super::MEMORY)
    }
}

/// How to read from the game, and how to write to it.
pub fn streams() -> io::Result<(File, File)> {
    // SAFETY: nothing else in this process uses the two, and they stay open until it ends.
    let [from, to] = [0, 1].map(|number| unsafe { File::from_raw_fd(number) });
    Ok((from, to))
}

/// Whether there is something to read, or the other side has ended. Doesn't wait.
pub fn has_arrived(from: &File) -> bool {
    let mut bytes: libc::c_int = 0;
    // SAFETY: the file is open, and the system writes one number.
    let result = unsafe { libc::ioctl(from.as_raw_fd(), libc::FIONREAD, &mut bytes) };
    result != 0 || bytes > 0
}

const MANY: libc::c_long = 1 << 16;

/// Closes what the game has passed on by mistake, such as a file that a library opened.
/// What this process opened itself closes with the start of another program.
pub fn close_others() {
    // SAFETY: asks for a number.
    let most = unsafe { libc::sysconf(libc::_SC_OPEN_MAX) };
    // It is negative if there is no limit.
    let most = if most < 0 { MANY } else { most.min(MANY) };
    for number in 3..most as libc::c_int {
        // SAFETY: no Rust value owns what was open before the program began.
        unsafe {
            let flags = libc::fcntl(number, libc::F_GETFD);
            if flags >= 0 && flags & libc::FD_CLOEXEC == 0 {
                libc::close(number);
            }
        }
    }
}

pub fn limit(what: Limit, most: u64) -> Result<(), String> {
    let limit = libc::rlimit {
        rlim_cur: most as libc::rlim_t,
        rlim_max: most as libc::rlim_t,
    };
    // SAFETY: `limit` outlives the call, which only reads it.
    match unsafe { libc::setrlimit(what, &limit) } {
        0 => Ok(()),
        _ => Err(format!("a limit: {}", io::Error::last_os_error())),
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub type Limit = libc::__rlimit_resource_t;
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub type Limit = libc::c_int;
