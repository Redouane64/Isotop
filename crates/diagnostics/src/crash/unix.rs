// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::ffi::{CStr, c_int, c_void};
use std::fmt::Write as _;
use std::fs::File;
use std::mem::{MaybeUninit, zeroed};
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::process::{ChildStdin, Command};
use std::ptr::null_mut;

use super::{Calls, Text, crashed};

const SIGNALS: [(c_int, &str, &str); 7] = [
    (libc::SIGSEGV, "SIGSEGV", "invalid memory access"),
    (libc::SIGBUS, "SIGBUS", "invalid memory access"),
    (libc::SIGILL, "SIGILL", "invalid instruction"),
    (libc::SIGFPE, "SIGFPE", "invalid calculation"),
    (libc::SIGTRAP, "SIGTRAP", "the code stopped itself"),
    (libc::SIGABRT, "SIGABRT", "the code stopped itself"),
    (libc::SIGSYS, "SIGSYS", "forbidden call of the system"),
];
/// Bytes for the handler in the main thread, whose own stack may be full. Other threads of
/// Rust can have only 8 KiB. The system needs up to half of that for the registers, and
/// the handler about 3 KiB if [`find_functions`] ran before.
const STACK: usize = 128 << 10;
/// So close to the end of the stack, it was most likely full.
const NEAR: usize = 64 << 10;

pub fn detach(command: &mut Command) {
    // Control+C in a terminal is meant for the program, which may still crash then.
    command.process_group(0);
}

pub fn into_file(to: ChildStdin) -> File {
    OwnedFd::from(to).into()
}

pub fn install() {
    find_functions();
    // It stays for as long as the program runs.
    let stack = Box::leak(vec![0u8; STACK].into_boxed_slice());
    // SAFETY: the stack and the handler live for ever, and the handler does only what is
    // allowed in one, except for looking up names, which can at worst hang.
    unsafe {
        let stack = libc::stack_t {
            ss_sp: stack.as_mut_ptr().cast(),
            ss_flags: 0,
            ss_size: STACK,
        };
        libc::sigaltstack(&stack, null_mut());
        let mut action: libc::sigaction = zeroed();
        action.sa_sigaction = handle as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        libc::sigemptyset(&mut action.sa_mask);
        for (signal, ..) in SIGNALS {
            libc::sigaction(signal, &action, null_mut());
        }
    }
}

/// Linux looks up what libraries call of each other at the first call, which takes 3 KiB of
/// the stack on processors with large registers. So that has to happen before a crash.
fn find_functions() {
    let mut calls = 0;
    // SAFETY: nothing else in this program uses this crate.
    unsafe {
        backtrace::trace_unsynchronized(|_| {
            calls += 1;
            calls < 3
        });
    }
    thread_name(&mut Text::default());
    own_start();
}

unsafe extern "C" fn handle(signal: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    // SAFETY: the system gives valid pointers to what it has stored about the thread.
    unsafe {
        let fault = Fault::new(signal, &*info);
        let registers = Registers::find(context);
        let (program, stack) = registers
            .as_ref()
            .map_or((0, 0), |found| (*found.program, *found.stack));
        let mut what = Text::default();
        fault.describe(stack, &mut what);
        crashed(libc::pthread_self() as usize, &what, |calls| {
            add_calls(calls, program, fault.address, registers)
        });
        // The system ends the program when this returns, as if nobody had looked.
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

struct Fault {
    signal: c_int,
    /// Where it was, if the system says so.
    address: Option<usize>,
    /// Another program or this one has sent the signal.
    is_sent: bool,
}

impl Fault {
    unsafe fn new(signal: c_int, info: &libc::siginfo_t) -> Self {
        let has_address = matches!(signal, libc::SIGSEGV | libc::SIGBUS | libc::SIGILL);
        let is_sent = info.si_code <= 0;
        // Linux uses this where the processor does not say the address.
        let is_known = !is_sent && !(cfg!(target_os = "linux") && info.si_code == 0x80);
        Self {
            signal,
            // SAFETY: these signals have one.
            address: (has_address && is_known).then(|| unsafe { info.si_addr() } as usize),
            is_sent,
        }
    }

    fn describe(&self, stack: usize, text: &mut Text) {
        let known = SIGNALS.iter().find(|(signal, ..)| *signal == self.signal);
        let (_, name, meaning) = known.unwrap_or(&(0, "unknown signal", "crash"));
        let _ = write!(text, "{meaning}");
        if let Some(address) = self.address {
            let _ = write!(text, " at {address:#x}");
            if stack != 0 && address.abs_diff(stack) < NEAR {
                text.add(b", probably because the stack was full");
            }
        }
        let _ = write!(text, " ({name})");
        if self.is_sent && self.signal != libc::SIGABRT {
            text.add(b", sent by a program");
        }
    }
}

/// Where the system has stored some registers of the crashed thread.
struct Registers {
    program: *mut usize,
    stack: *mut usize,
    /// Holds where the last call returns to. Without it, that is on the stack.
    link: Option<*mut usize>,
    /// Points to where the last function has stored the same of its caller, and where it
    /// returns to. Only macOS makes all code keep it.
    #[cfg(target_os = "macos")]
    frame: usize,
}

impl Registers {
    /// `None` for processors that nobody has looked up yet. The report then has less.
    #[allow(unused_variables, clippy::unnecessary_cast)]
    unsafe fn find(context: *mut c_void) -> Option<Self> {
        let context = context.cast::<libc::ucontext_t>();
        // SAFETY: the caller has a valid context of this system.
        unsafe {
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            return Some(Self {
                program: (&raw mut (*context).uc_mcontext.gregs[libc::REG_RIP as usize]).cast(),
                stack: (&raw mut (*context).uc_mcontext.gregs[libc::REG_RSP as usize]).cast(),
                link: None,
            });
            #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
            return Some(Self {
                program: (&raw mut (*context).uc_mcontext.pc).cast(),
                stack: (&raw mut (*context).uc_mcontext.sp).cast(),
                link: Some((&raw mut (*context).uc_mcontext.regs[30]).cast()),
            });
            #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
            return Some(Self {
                program: (&raw mut (*(*context).uc_mcontext).__ss.__rip).cast(),
                stack: (&raw mut (*(*context).uc_mcontext).__ss.__rsp).cast(),
                link: None,
                frame: (*(*context).uc_mcontext).__ss.__rbp as usize,
            });
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            return Some(Self {
                program: (&raw mut (*(*context).uc_mcontext).__ss.__pc).cast(),
                stack: (&raw mut (*(*context).uc_mcontext).__ss.__sp).cast(),
                link: Some((&raw mut (*(*context).uc_mcontext).__ss.__lr).cast()),
                frame: (*(*context).uc_mcontext).__ss.__fp as usize,
            });
            #[allow(unreachable_code)]
            None
        }
    }

    /// Pretends that the call which led nowhere has returned.
    unsafe fn go_back(&self) {
        // SAFETY: these point into the stored context. The stack is readable right after a
        // call, and if it is not, the report ends here.
        unsafe {
            match self.link {
                Some(link) => *self.program = *link,
                None => {
                    *self.program = *(*self.stack as *const usize);
                    *self.stack += size_of::<usize>();
                }
            }
        }
    }
}

/// `program` is the instruction that failed.
unsafe fn add_calls(
    calls: &mut Calls,
    program: usize,
    address: Option<usize>,
    registers: Option<Registers>,
) {
    let Some(registers) = registers else {
        return;
    };
    calls.add(program);
    // SAFETY: as for the caller.
    unsafe {
        // Code called something that is no code, such as a function that a driver doesn't
        // have. Nothing says who the caller is, unless the search starts there.
        let stack = *registers.stack;
        if address == Some(program) {
            registers.go_back();
            calls.add(*registers.program);
        }
        add_callers(calls, &registers);
        // What looks at the program next has to find the crash.
        *registers.program = program;
        *registers.stack = stack;
    }
}

#[cfg(not(target_os = "macos"))]
unsafe fn add_callers(calls: &mut Calls, registers: &Registers) {
    // First come the calls of this handler.
    let mut is_past = false;
    // SAFETY: nothing else in this program uses this crate, and a hang is noticed.
    unsafe {
        let start = *registers.program;
        backtrace::trace_unsynchronized(|frame| {
            let here = frame.ip() as usize;
            if is_past {
                return here != 0 && calls.add(here);
            }
            is_past = here == start;
            true
        });
    }
}

/// The unwinder of macOS does not get from the stack of the handler to the one before.
#[cfg(target_os = "macos")]
unsafe fn add_callers(calls: &mut Calls, registers: &Registers) {
    /// The rest can be a signature, in libraries of the system.
    const ADDRESS: usize = (1 << 47) - 1;
    let mut frame = registers.frame;
    // SAFETY: if the stack is broken, the report ends here.
    unsafe {
        let is_frame = |frame: usize| frame != 0 && frame.is_multiple_of(size_of::<usize>());
        let returns = |frame: usize| *((frame + size_of::<usize>()) as *const usize) & ADDRESS;
        // A function that calls no others keeps no frame, so its caller is only here. In
        // others, this can be a place in the function itself.
        if let Some(link) = registers.link {
            let caller = *link & ADDRESS;
            let is_known = caller == *registers.program
                || is_frame(frame) && returns(frame) == caller
                || find(caller).is_none();
            if !is_known {
                calls.add(caller);
            }
        }
        while is_frame(frame) && returns(frame) != 0 && calls.add(returns(frame)) {
            let next = *(frame as *const usize);
            // The stack grows down, so callers are always further up.
            if next <= frame {
                break;
            }
            frame = next;
        }
    }
}

pub fn thread_name(to: &mut Text) {
    let mut name = [0; 64];
    // SAFETY: the system writes at most this many bytes, and a zero at the end.
    unsafe {
        if libc::pthread_getname_np(libc::pthread_self(), name.as_mut_ptr(), name.len()) == 0 {
            to.add(CStr::from_ptr(name.as_ptr()).to_bytes());
        }
    }
}

fn find(address: usize) -> Option<libc::Dl_info> {
    let mut found = MaybeUninit::uninit();
    // SAFETY: if the system finds something, it fills this.
    unsafe {
        let is_found = libc::dladdr(address as *const _, found.as_mut_ptr()) != 0;
        is_found.then(|| found.assume_init())
    }
}

/// Describes the address, and returns where its file begins in memory.
pub fn module(address: usize, to: &mut Text) -> Option<usize> {
    let found = find(address)?;
    let start = found.dli_fbase as usize;
    // SAFETY: both texts are a part of a file that stays loaded.
    unsafe {
        if !found.dli_fname.is_null() {
            // Only the name, because folders can have the name of the person.
            let path = CStr::from_ptr(found.dli_fname).to_bytes();
            to.add(path.rsplit(|byte| *byte == b'/').next().unwrap_or_default());
        }
        let _ = write!(to, " + {:#x}", address - start);
        if !found.dli_sname.is_null() {
            to.add(b" ");
            to.add(CStr::from_ptr(found.dli_sname).to_bytes());
        }
    }
    Some(start)
}

/// Where this program begins in memory.
pub fn own_start() -> usize {
    find(own_start as *const () as usize).map_or(0, |found| found.dli_fbase as usize)
}

/// The program that is watched.
pub struct Process(libc::pid_t);

impl Process {
    pub fn open(id: u32) -> Self {
        Self(id as libc::pid_t)
    }

    /// Only for a program that still holds its end of the pipe, so its number is its own.
    pub fn end(&self) {
        // SAFETY: this only sends a signal.
        unsafe { libc::kill(self.0, libc::SIGKILL) };
    }

    /// Every crash is told here. Whatever else ends a program was meant to.
    pub fn crash(&self) -> Option<String> {
        None
    }
}
