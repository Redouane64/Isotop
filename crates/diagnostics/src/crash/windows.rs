// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fmt::Write as _;
use std::fs::File;
use std::os::windows::io::OwnedHandle;
use std::os::windows::process::CommandExt;
use std::process::{ChildStdin, Command};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, LocalFree, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, RtlLookupFunctionEntry,
    RtlVirtualUnwind, SetUnhandledExceptionFilter,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW, GetModuleHandleW,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentThread, GetCurrentThreadId, GetExitCodeProcess,
    GetThreadDescription, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};

use super::{Calls, Text, crashed};

const ACCESS: u32 = 0xC000_0005;
const ABORTED: u32 = 0xC000_0409;
/// A program that crashes ends with one of these as its exit code, which others don't use.
const CODES: [(u32, &str); 11] = [
    (ACCESS, "invalid memory access"),
    (0xC000_0006, "a file in memory can't be read"),
    (0xC000_001D, "invalid instruction"),
    (0xC000_008E, "division by zero"),
    (0xC000_0094, "division by zero"),
    (0xC000_0096, "forbidden instruction"),
    (0xC000_00FD, "the stack was full"),
    (0xC000_0374, "memory was overwritten"),
    (ABORTED, "the code stopped itself"),
    (0x8000_0003, "the code stopped itself"),
    (0xE06D_7363, "a C++ error that nobody handled"),
];
/// How long the system may take to end a program that has closed everything.
const MOST_ENDING: u32 = 10_000;

pub fn detach(command: &mut Command) {
    // Without this, a program without a console would get one for its second process. And
    // Control+C is meant for the program, which may still crash then.
    command.creation_flags(CREATE_NO_WINDOW);
}

pub fn into_file(to: ChildStdin) -> File {
    OwnedHandle::from(to).into()
}

pub fn install() {
    // SAFETY: the function stays for ever. Rust leaves each of its threads enough room
    // for it when the stack is full.
    unsafe { SetUnhandledExceptionFilter(Some(handle)) };
}

unsafe extern "system" fn handle(exception: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the system gives valid pointers to what it has stored about the thread.
    unsafe {
        let record = &*(*exception).ExceptionRecord;
        let code = record.ExceptionCode as u32;
        // For invalid access: 0 for reading, 1 for writing, 8 for running, and where.
        let [kind, address] = [0, 1].map(|i| record.ExceptionInformation[i]);
        let is_access = code == ACCESS && record.NumberParameters >= 2;
        let mut what = Text::default();
        what.add(meaning(code).unwrap_or("crash").as_bytes());
        if is_access {
            let _ = write!(what, " at {address:#x}");
        }
        let _ = write!(what, " ({code:#x})");
        crashed(GetCurrentThreadId() as usize, &what, |calls| {
            add_calls(calls, &*(*exception).ContextRecord, is_access && kind == 8)
        });
    }
    // The system goes on as if nobody had looked, and ends the program.
    EXCEPTION_CONTINUE_SEARCH
}

fn meaning(code: u32) -> Option<&'static str> {
    let known = CODES.iter().find(|(known, _)| *known == code);
    known.map(|(_, meaning)| *meaning)
}

fn place(context: &CONTEXT) -> (usize, usize) {
    #[cfg(target_arch = "x86_64")]
    return (context.Rip as usize, context.Rsp as usize);
    #[cfg(target_arch = "aarch64")]
    return (context.Pc as usize, context.Sp as usize);
}

/// Returns from a function that the system knows nothing about.
unsafe fn go_back(context: &mut CONTEXT) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: the stack is readable right after a call, and if it is not, the report ends
    // here.
    unsafe {
        context.Rip = *(context.Rsp as *const u64);
        context.Rsp += 8;
    }
    #[cfg(target_arch = "aarch64")]
    // SAFETY: both ways to name this register are the same memory.
    unsafe {
        context.Pc = context.Anonymous.Anonymous.Lr;
    }
}

/// `led_nowhere`: code called something that is no code, such as a function that a driver
/// doesn't have.
unsafe fn add_calls(calls: &mut Calls, crash: &CONTEXT, led_nowhere: bool) {
    #[repr(C, align(16))]
    struct Aligned(CONTEXT);
    let mut context = Aligned(*crash);
    let (mut here, mut stack) = place(&context.0);
    let mut is_first = true;
    while calls.add(here) {
        // SAFETY: this only reads the stack of this thread. If that is broken, the report
        // ends here.
        unsafe {
            let mut start = 0;
            let function = RtlLookupFunctionEntry(here as _, &mut start, null_mut());
            if !function.is_null() && !(is_first && led_nowhere) {
                let (mut data, mut frame) = (null_mut(), 0);
                RtlVirtualUnwind(
                    0,
                    start,
                    here as _,
                    function,
                    &mut context.0,
                    &mut data,
                    &mut frame,
                    null_mut(),
                );
            } else if is_first {
                go_back(&mut context.0);
            } else {
                return;
            }
        }
        is_first = false;
        let before = (here, stack);
        (here, stack) = place(&context.0);
        if here == 0 || (here, stack) == before {
            return;
        }
    }
}

fn add_wide(text: &[u16], to: &mut Text) {
    for letter in char::decode_utf16(text.iter().copied()) {
        let _ = to.write_char(letter.unwrap_or(char::REPLACEMENT_CHARACTER));
    }
}

pub fn thread_name(to: &mut Text) {
    let mut name = null_mut();
    // SAFETY: the system gives a text that ends with a zero, and wants it back.
    unsafe {
        if GetThreadDescription(GetCurrentThread(), &mut name) >= 0 && !name.is_null() {
            let length = (0..64).take_while(|i| *name.add(*i) != 0).count();
            add_wide(std::slice::from_raw_parts(name, length), to);
            LocalFree(name.cast());
        }
    }
}

/// Describes the address, and returns where its file begins in memory.
pub fn module(address: usize, to: &mut Text) -> Option<usize> {
    let mut module: HMODULE = null_mut();
    let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let mut path = [0; 300];
    // SAFETY: with these flags, the address can be any, and the system writes at most as
    // much as there is room for.
    let length = unsafe {
        if GetModuleHandleExW(how, address as _, &mut module) == 0 {
            return None;
        }
        GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) as usize
    };
    let path = &path[..length.min(path.len())];
    // Only the name, because folders can have the name of the person.
    let name = path.rsplit(|letter| *letter == u16::from(b'\\')).next();
    add_wide(name.unwrap_or_default(), to);
    let start = module as usize;
    let _ = write!(to, " + {:#x}", address - start);
    Some(start)
}

/// Where this program begins in memory.
pub fn own_start() -> usize {
    // SAFETY: without a name, this only returns a number.
    unsafe { GetModuleHandleW(null()) as usize }
}

/// The program that is watched. Empty if the system did not let us open it.
pub struct Process(HANDLE);

impl Process {
    pub fn open(id: u32) -> Self {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        // SAFETY: this only opens it.
        Self(unsafe { OpenProcess(rights, 0, id) })
    }

    pub fn end(&self) {
        // SAFETY: a wrong handle only makes it fail.
        unsafe { TerminateProcess(self.0, ACCESS) };
    }

    /// Some crashes end a program at once, so that it can't tell about them.
    pub fn crash(&self) -> Option<String> {
        let mut code = 0;
        // SAFETY: a wrong handle only makes these fail.
        let has_ended = unsafe {
            WaitForSingleObject(self.0, MOST_ENDING) == WAIT_OBJECT_0
                && GetExitCodeProcess(self.0, &mut code) != 0
        };
        let meaning = meaning(code).filter(|_| has_ended)?;
        Some(format!("{meaning} ({code:#x})"))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: nothing uses it any more.
        unsafe { CloseHandle(self.0) };
    }
}
