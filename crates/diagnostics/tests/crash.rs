// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Crashes a real process and checks what it leaves behind.

use std::process::Command;
use std::{env, fs, path::PathBuf};

const USER_FOLDER: &str = "ISOTOPE_CRASH_TEST_FOLDER";

/// Does nothing unless started by the test below.
#[test]
fn crashing_child() {
    let Ok(folder) = env::var(USER_FOLDER) else {
        return;
    };
    let config = diagnostics::Config {
        program: "game",
        version: "1.2.3",
        user_folder: Some(folder.into()),
        console: "info",
    };
    let diagnostics = diagnostics::init(config).unwrap();
    diagnostics.set_fact("renderer", "test card");
    tracing::debug!(map = "lab", "map loaded");
    // Text from a server must not be able to forge log lines.
    let name = "eve\n{\"level\":\"ERROR\"}\u{1b}[31m";
    tracing::info!(name, "player joined");
    assert_eq!(diagnostics::crash_report(), None);
    let crash = std::panic::catch_unwind(|| panic!("the door has no key"));
    println!("report: {}", diagnostics::crash_report().unwrap().display());
    std::panic::resume_unwind(crash.unwrap_err());
}

#[test]
fn a_crash_leaves_a_log_and_a_report() {
    let folder: PathBuf = env::temp_dir().join(format!("isotope-crash-{}", std::process::id()));
    let child = Command::new(env::current_exe().unwrap())
        .args(["--exact", "crashing_child", "--nocapture"])
        .env(USER_FOLDER, &folder)
        .env_remove("ISOTOPE_LOG_FOLDER")
        .output()
        .unwrap();
    assert!(!child.status.success());

    let directory = folder.join("logs");
    let said = String::from_utf8(child.stdout).unwrap();
    let (_, path) = said.split_once("report: ").unwrap();
    let path = PathBuf::from(path.lines().next().unwrap());
    assert!(path.is_file() && path.starts_with(&directory), "{said}");

    let read = |part: &str| {
        let mut files = fs::read_dir(&directory).unwrap().map(|e| e.unwrap().path());
        fs::read_to_string(files.find(|p| p.to_str().unwrap().contains(part)).unwrap()).unwrap()
    };
    let report = read("game-crash-");
    for expected in [
        "game 1.2.3 crashed",
        "renderer: test card",
        "the door has no key",
        "map loaded",
        "crash.rs",
    ] {
        assert!(
            report.contains(expected),
            "missing {expected:?} in:\n{report}"
        );
    }
    let log = read("game-log-");
    assert_eq!(log.lines().count(), 4, "{log}");
    assert!(
        log.lines().all(|line| line.starts_with("{\"timestamp\"")),
        "{log}"
    );
    assert!(log.lines().last().unwrap().contains("the door has no key"));
    assert!(!log.contains('\u{1b}'));
    fs::remove_dir_all(folder).unwrap();
}
