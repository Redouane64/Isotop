// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

/// The bytes of this program that are in the memory of the computer now. `None` where the
/// system doesn't say.
#[cfg(target_os = "linux")]
pub fn used() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    let kilobytes: u64 = line.trim().strip_suffix(" kB")?.trim().parse().ok()?;
    Some(kilobytes * 1024)
}

#[cfg(windows)]
pub fn used() -> Option<u64> {
    /// `PROCESS_MEMORY_COUNTERS`
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        others: [usize; 6],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut ();
        fn K32GetProcessMemoryInfo(process: *mut (), counters: *mut Counters, size: u32) -> i32;
    }
    let size = size_of::<Counters>() as u32;
    let mut counters = Counters {
        size,
        ..Default::default()
    };
    // SAFETY: the handle always stands for this process, and the counters have that size.
    let is_there = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (is_there != 0).then_some(counters.working_set as u64)
}

#[cfg(target_os = "macos")]
pub fn used() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: the buffer has room for `size` bytes.
    let written = unsafe {
        let place = info.as_mut_ptr().cast();
        libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTASKINFO, 0, place, size)
    };
    // SAFETY: the system filled all of it, and zeros are valid too.
    (written == size).then(|| unsafe { info.assume_init() }.pti_resident_size)
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
pub fn used() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(any(target_os = "linux", windows, target_os = "macos"))]
    fn more_memory_shows() {
        const MORE: usize = 64 << 20;
        let before = super::used().unwrap();
        let block = std::hint::black_box(vec![1_u8; MORE]);
        let after = super::used().unwrap();
        // Something else can have given a little back.
        assert!(after > before + MORE as u64 / 2, "{before} {after}");
        drop(block);
    }
}
