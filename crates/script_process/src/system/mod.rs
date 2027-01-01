// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What only the system can do: start the restricted process, and restrict it.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
mod other {
    /// Scripts of strangers don't run there at all.
    pub fn restrict() -> Result<(), String> {
        Err("nobody has written that for this system yet".into())
    }
}

#[cfg(target_os = "linux")]
pub use linux::restrict;
#[cfg(target_os = "macos")]
pub use macos::restrict;
#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
pub use other::restrict;
#[cfg(unix)]
pub use unix::{Child, has_arrived, streams, this_program};
#[cfg(windows)]
pub use windows::{Child, has_arrived, restrict, streams, this_program};

/// Bytes for all scripts of a game and for the program itself. Each script has a much
/// smaller limit of its own, so this is only for what gets around it.
const MEMORY: u64 = 512 << 20;
