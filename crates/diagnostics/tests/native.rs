// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Crashes a real process in ways that Rust doesn't notice, and checks what the process
//! that watches it writes. That has to begin in `main`, so Cargo can't run these itself.

use std::hint::black_box;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Output};
use std::{env, fs};

/// What called all of them.
const MAIN: &str = " native::main";
/// The one that [`library`] crashes in.
const LIBRARY: &str = if cfg!(windows) {
    "ntdll.dll + 0x"
} else if cfg!(target_os = "macos") {
    "libsystem_platform.dylib + 0x"
} else {
    "libc.so.6 + 0x"
};
/// On Windows, the names of most functions are debug information, which release builds lack.
const HAS_NAMES: bool = cfg!(not(windows)) || cfg!(debug_assertions);
const CRASH: &str = "crash-like-this";

fn main() -> ExitCode {
    if let Some(code) = diagnostics::serve() {
        return code;
    }
    let args: Vec<_> = env::args().skip(1).collect();
    if let [first, how, folder] = &args[..]
        && first == CRASH
    {
        return crash(how, folder);
    }
    a_crash_leaves_a_report();
    the_end_of_a_program_leaves_none();
    println!("test native ... ok");
    ExitCode::SUCCESS
}

/// The child.
fn crash(how: &str, folder: &str) -> ExitCode {
    let config = diagnostics::Config {
        program: "game",
        version: "1.2.3",
        user_folder: Some(folder.into()),
        console: "off",
    };
    let diagnostics = diagnostics::init(config).unwrap();
    diagnostics.set_fact("renderer", "test card");
    for number in 0..300 {
        tracing::debug!(number, "map loaded");
    }
    match how {
        "access" => access(black_box(16)),
        "thread" => {
            let thread = std::thread::Builder::new().name("sound".into());
            let _ = thread.spawn(|| access(black_box(16))).unwrap().join();
        }
        "nowhere" => nowhere(black_box(8)),
        "stack" => {
            overflow(black_box(1));
        }
        "abort" => std::process::abort(),
        "library" => library(),
        "failure" => return ExitCode::FAILURE,
        "exit" => std::process::exit(3),
        "panic" => panic!("the door has no key"),
        "killed" => {
            let mut child = Command::new(env::current_exe().unwrap())
                .args([CRASH, "wait", folder])
                .spawn()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(500));
            child.kill().unwrap();
            child.wait().unwrap();
        }
        "wait" => std::thread::sleep(std::time::Duration::from_secs(60)),
        _ => {}
    }
    ExitCode::SUCCESS
}

#[inline(never)]
fn access(address: usize) {
    // SAFETY: none. It has to crash.
    unsafe { (address as *mut u32).write_volatile(1) };
}

/// As with a function that the driver doesn't have.
#[inline(never)]
fn nowhere(address: usize) {
    // SAFETY: none. It has to crash.
    unsafe { std::mem::transmute::<usize, extern "C" fn()>(address)() };
    black_box(address);
}

#[inline(never)]
fn overflow(depth: u64) -> u64 {
    let room = black_box([depth; 100]);
    if depth == 0 {
        return 0;
    }
    overflow(depth + 1) + room[3]
}

#[cfg(unix)]
#[inline(never)]
fn library() {
    // SAFETY: none. It has to crash.
    black_box(unsafe { libc::strlen(black_box(8 as *const _)) });
}

#[cfg(windows)]
#[inline(never)]
fn library() {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlVirtualUnwind;
    let nothing = || black_box(8 as *mut std::ffi::c_void);
    // SAFETY: none. It has to crash.
    unsafe {
        RtlVirtualUnwind(
            0,
            8,
            8,
            nothing().cast(),
            nothing().cast(),
            nothing().cast(),
            nothing().cast(),
            nothing().cast(),
        );
    }
    black_box(nothing());
}

fn run(how: &str) -> (Output, Vec<String>, String) {
    let folder: PathBuf = env::temp_dir().join(format!("isotope-{how}-{}", std::process::id()));
    let output = Command::new(env::current_exe().unwrap())
        .args([CRASH, how])
        .arg(&folder)
        .env_remove("ISOTOPE_LOG_FOLDER")
        .output()
        .unwrap();
    let files = fs::read_dir(folder.join("logs")).unwrap();
    let files: Vec<_> = files.map(|file| file.unwrap().path()).collect();
    let reports = files
        .iter()
        .filter(|path| path.to_str().unwrap().contains("game-crash-"))
        .map(|path| fs::read_to_string(path).unwrap())
        .collect();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    // Another process can still have its log open on Windows.
    let _ = fs::remove_dir_all(folder);
    (output, reports, said)
}

fn a_crash_leaves_a_report() {
    // What the report has to say about each.
    let kinds: &[(&str, &[&str])] = &[
        (
            "access",
            &["invalid memory access at 0x10", "native::access", MAIN],
        ),
        (
            "thread",
            &[
                "invalid memory access at 0x10",
                "native::access",
                "thread: sound",
            ],
        ),
        (
            "nowhere",
            &["invalid memory access at 0x8", "native::nowhere", MAIN],
        ),
        (
            "stack",
            &["the stack was full", "native::overflow", "the same again"],
        ),
        ("abort", &["the code stopped itself"]),
        (
            "library",
            &["invalid memory access", LIBRARY, "native::library", MAIN],
        ),
    ];
    for (how, expected) in kinds {
        let (output, reports, said) = run(how);
        assert!(!output.status.success(), "{how}");
        let [report] = &reports[..] else {
            panic!("{how} left {} reports: {said}", reports.len());
        };
        let always = ["game 1.2.3 crashed\nsystem: ", "Last messages:\n"];
        for expected in expected.iter().chain(&always) {
            // Then it still says where in the program that is.
            let expected = match expected.starts_with("native::") && !HAS_NAMES {
                true => ": native-",
                false => expected,
            };
            assert!(
                report.contains(expected),
                "{how} has no {expected:?}:\n{report}"
            );
        }
        // Windows doesn't let a program tell about this one, so the log has to do.
        if report.contains("renderer: test card") {
            assert!(
                report.contains("DEBUG native: map loaded number=299"),
                "{report}"
            );
        } else {
            assert!(
                cfg!(windows) && report.contains("\"number\":299"),
                "{report}"
            );
        }
        assert!(
            !report.contains("number=99\n"),
            "only the newest 200:\n{report}"
        );
        assert!(
            said.contains("A crash report was saved to"),
            "{how}: {said}"
        );
        let private = env::current_exe().unwrap();
        let private = private.parent().unwrap().to_str().unwrap();
        assert!(!report.contains(private), "{how} names folders:\n{report}");
    }
}

fn the_end_of_a_program_leaves_none() {
    for (how, expected) in [
        ("end", 0),
        ("failure", 0),
        ("exit", 0),
        ("killed", 0),
        ("panic", 1),
    ] {
        let (_, reports, said) = run(how);
        assert_eq!(reports.len(), expected, "{how}: {said}");
    }
}
