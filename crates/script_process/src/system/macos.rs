// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! macOS forbids the process everything that its sandbox knows: files, the network, other
//! processes and programs, and the services of the system. What is open stays open, which
//! are only the two pipes.

use super::unix::{close_others, limit};
use std::ffi::{CStr, c_char, c_int};
use std::ptr;
use std::time::Duration;

const RULES: &CStr = c"(version 1)(deny default)";

unsafe extern "C" {
    /// Apple calls it deprecated, but has no other way without a signed app for this.
    /// Browsers use it as well.
    fn sandbox_init(rules: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
}

pub fn restrict() -> Result<(), String> {
    close_others();
    for what in [libc::RLIMIT_CORE, libc::RLIMIT_FSIZE] {
        limit(what, 0)?;
    }
    // Ends it some time after a game that crashed. A game that goes on starts another one.
    limit(libc::RLIMIT_CPU, 60 * 60)?;
    let mut error = ptr::null_mut();
    // SAFETY: the rules end with a zero, and the system writes only to `error`.
    if unsafe { sandbox_init(RULES.as_ptr(), 0, &mut error) } == 0 {
        return Ok(());
    }
    if error.is_null() {
        return Err("sandbox_init failed".into());
    }
    // SAFETY: the system has put a text there, which nobody frees.
    Err(unsafe { CStr::from_ptr(error) }.to_string_lossy().into())
}

fn usage(process: u32) -> Option<libc::rusage_info_v0> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v0>::zeroed();
    let place = usage.as_mut_ptr().cast();
    // SAFETY: the buffer has the size that belongs to this kind.
    let result = unsafe { libc::proc_pid_rusage(process as c_int, libc::RUSAGE_INFO_V0, place) };
    // SAFETY: the system filled it, and zeros are valid too.
    (result == 0).then(|| unsafe { usage.assume_init() })
}

/// Bytes that this process uses.
pub fn memory(process: u32) -> Option<u64> {
    usage(process).map(|usage| usage.ri_phys_footprint)
}

unsafe extern "C" {
    fn mach_timebase_info(unit: *mut [u32; 2]) -> c_int;
}

/// How long it has calculated.
pub fn worked(process: u32) -> Option<Duration> {
    let usage = usage(process)?;
    // The system counts in a unit of its own, and says how many nanoseconds it has, as a
    // fraction.
    let mut unit = [0; 2];
    // SAFETY: the system writes two numbers of 32 bits.
    unsafe { mach_timebase_info(&mut unit) };
    let [above, below] = unit.map(u128::from);
    let time = u128::from(usage.ri_user_time) + u128::from(usage.ri_system_time);
    let time = (time * above).checked_div(below)?;
    Some(Duration::from_nanos(time as u64))
}
