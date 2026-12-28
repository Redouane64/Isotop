// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The pass on every change, and proof that it would notice a broken reader.

use fuzz::{Shape, TARGETS, Target};
use std::fs;
use std::process::Command;
use std::time::Duration;

/// The same inputs every time, so that a change is not blamed for an old
/// mistake. The nightly run looks for new ones.
#[test]
fn a_short_pass_over_every_target() {
    let targets: Vec<_> = TARGETS.iter().collect();
    let failures = fuzz::run_all(&targets, Duration::from_secs(3), 1);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_kept_failure_belongs_to_a_target() {
    for entry in fs::read_dir(fuzz::failures_directory()).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(
            name == "README.md" || TARGETS.iter().any(|t| t.name == name),
            "there is no target {name}"
        );
    }
}

/// Reads "ok" correctly, and anything else that starts with a zero badly.
static BROKEN: Target = Target {
    name: "broken",
    readers: &[],
    shape: Shape::Packet,
    seeds: || vec![b"ok".into()],
    max_len: 100,
    max_memory: 1 << 20,
    max_time: Duration::from_secs(1),
    run: |input| {
        if input.first() == Some(&0) {
            match std::env::var("BROKEN").unwrap().as_str() {
                "panic" => panic!("on purpose"),
                "memory" => drop(std::hint::black_box(vec![1u8; 2 << 20])),
                "hang" => std::thread::sleep(Duration::from_secs(60)),
                "overflow" => assert!(deep(0) > 0),
                _ => unreachable!(),
            }
        }
        input == b"ok"
    },
};

#[allow(unconditional_recursion)]
fn deep(n: u64) -> u64 {
    std::hint::black_box(deep(std::hint::black_box(n + 1))) + 1
}

/// Not a test itself: the one below runs it in a process of its own.
#[test]
#[ignore = "breaks on purpose"]
fn broken_reader() {
    fuzz::fuzz(&BROKEN, Duration::from_secs(20), 1).unwrap();
}

#[test]
fn a_broken_reader_is_noticed_and_its_input_kept() {
    for (how, message) in [
        ("panic", "it panicked"),
        ("memory", "too much memory"),
        ("hang", "took too long"),
        ("overflow", "stack"),
    ] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "broken_reader", "--ignored"])
            .env("BROKEN", how)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let kept = fuzz::input_path(&BROKEN, child.id());
        let output = child.wait_with_output().unwrap();
        assert!(!output.status.success(), "{how} was not noticed");
        let text = [output.stdout, output.stderr].concat();
        let text = String::from_utf8_lossy(&text);
        assert!(text.contains(message), "{how}: {text}");
        assert_eq!(fs::read(&kept).unwrap().first(), Some(&0), "{how}");
        fs::remove_file(kept).unwrap();
    }
}
