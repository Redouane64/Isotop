// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Linux asks a filter about each call of the system. It allows only what a program needs
//! to calculate, and to use the two pipes that are open. Everything else fails: files,
//! the network, other processes and programs, and memory that can be executed.

use super::unix::{close_others, limit};
use std::io;

#[cfg(target_arch = "x86_64")]
const PROCESSOR: u32 = 0xc000_003e;
#[cfg(target_arch = "aarch64")]
const PROCESSOR: u32 = 0xc000_00b7;
/// The filter would have to know its calls.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const PROCESSOR: u32 = 0;

const ALLOWED: &[libc::c_long] = &[
    libc::SYS_read,
    libc::SYS_write,
    libc::SYS_brk,
    libc::SYS_munmap,
    libc::SYS_mremap,
    libc::SYS_madvise,
    libc::SYS_futex,
    libc::SYS_clock_gettime,
    libc::SYS_clock_nanosleep,
    libc::SYS_sched_yield,
    libc::SYS_getrandom,
    libc::SYS_sigaltstack,
    libc::SYS_rt_sigprocmask,
    // Without these two, a program that fails would never end.
    libc::SYS_rt_sigaction,
    libc::SYS_rt_sigreturn,
    libc::SYS_restart_syscall,
    libc::SYS_set_robust_list,
    libc::SYS_rseq,
    libc::SYS_exit,
    libc::SYS_exit_group,
];
/// Calls that an input decides about, from its place.
const ALLOWED_WITH: &[(libc::c_long, u32, Input)] = &[
    (libc::SYS_mmap, 2, Input::Without(libc::PROT_EXEC as u32)),
    (
        libc::SYS_mprotect,
        2,
        Input::Without(libc::PROT_EXEC as u32),
    ),
    // A thread, and not a process. Languages may use some.
    (libc::SYS_clone, 0, Input::With(libc::CLONE_THREAD as u32)),
    // How much there is to read.
    (libc::SYS_ioctl, 1, Input::Is(libc::FIONREAD as u32)),
];

enum Input {
    /// It has this bit.
    With(u32),
    Without(u32),
    Is(u32),
}

/// Where the filter finds the parts of a call, in `seccomp_data`.
const CALL: u32 = 0;
const CALL_PROCESSOR: u32 = 4;
/// The lower half of the first, on the processors above. Each has 8 bytes.
const INPUTS: u32 = 16;

pub fn restrict() -> Result<(), String> {
    if PROCESSOR == 0 {
        return Err("nobody has written that for this processor yet".into());
    }
    close_others();
    limit(libc::RLIMIT_AS, super::MEMORY)?;
    for what in [libc::RLIMIT_CORE, libc::RLIMIT_FSIZE, libc::RLIMIT_NOFILE] {
        limit(what, 0)?;
    }
    let failed = |what: &str| format!("{what}: {}", io::Error::last_os_error());
    let filter = filter();
    let program = libc::sock_fprog {
        len: filter.len() as u16,
        filter: filter.as_ptr().cast_mut(),
    };
    // SAFETY: the calls only change what this process may do, and `program` points to a
    // filter of that length that outlives them.
    unsafe {
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
            return Err(failed("no new privileges"));
        }
        // Ends it together with the thread of the game that has started it, even if the
        // game crashes. That thread lives as long as the game wants the process.
        if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) != 0 {
            return Err(failed("the end of the game"));
        }
        // For every thread, if a library has started one.
        let (kind, flags) = (
            libc::SECCOMP_SET_MODE_FILTER,
            libc::SECCOMP_FILTER_FLAG_TSYNC,
        );
        if libc::syscall(libc::SYS_seccomp, kind, flags, &program) != 0 {
            return Err(failed("seccomp"));
        }
    }
    Ok(())
}

fn filter() -> Vec<libc::sock_filter> {
    let step = |code: u32, k: u32, jt: u8, jf: u8| libc::sock_filter {
        code: code as u16,
        jt,
        jf,
        k,
    };
    let load = |place| step(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, place, 0, 0);
    let end = |action| step(libc::BPF_RET | libc::BPF_K, action, 0, 0);
    // Both go on after the next step if it is not so.
    let is = |value| step(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, value, 0, 1);
    let has = |bit| step(libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K, bit, 0, 1);
    let allow = || end(libc::SECCOMP_RET_ALLOW);
    let refuse = |error| end(libc::SECCOMP_RET_ERRNO | error as u32);

    let mut steps = vec![
        load(CALL_PROCESSOR),
        is(PROCESSOR),
        step(libc::BPF_JMP | libc::BPF_JA, 1, 0, 0),
        end(libc::SECCOMP_RET_KILL_PROCESS),
        load(CALL),
    ];
    for call in ALLOWED {
        steps.extend([is(*call as u32), allow()]);
    }
    for (call, place, input) in ALLOWED_WITH {
        let (found, then, otherwise) = match input {
            Input::With(bit) => (has(*bit), allow(), refuse(libc::EPERM)),
            Input::Without(bit) => (has(*bit), refuse(libc::EPERM), allow()),
            Input::Is(value) => (is(*value), allow(), refuse(libc::EPERM)),
        };
        let skip_rest = step(
            libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K,
            *call as u32,
            0,
            4,
        );
        steps.extend([skip_rest, load(INPUTS + place * 8), found, then, otherwise]);
    }
    // The filter can't see its inputs. Without it, the C library uses `clone`.
    steps.extend([is(libc::SYS_clone3 as u32), refuse(libc::ENOSYS)]);
    steps.push(refuse(libc::EPERM));
    steps
}
