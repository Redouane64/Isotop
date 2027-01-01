// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The window tells about a crash of an earlier run, and shows where the reports are.

mod editor;

use diagnostics::Diagnostics;
use editor::*;
use isotope_editor::crashes::CrashReports;
use isotope_editor::window::Editor;
use platform_api::Key;
use serde_json::json;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

const TITLE: &str = "Isotope crashed earlier";

thread_local! {
    /// What would have been opened on the screen. Each test has a thread of its own.
    static OPENED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

fn opened() -> Vec<PathBuf> {
    OPENED.take()
}

/// A program has only one log, so the tests take turns.
fn log() -> MutexGuard<'static, Diagnostics> {
    static LOG: LazyLock<Mutex<Diagnostics>> = LazyLock::new(|| {
        let folder = format!("crashes-{}", std::process::id());
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(folder);
        let config = diagnostics::Config {
            // Somebody may have chosen the folder, and their reports must stay.
            program: "window-test",
            version: "0",
            user_folder: Some(folder),
            console: "warn",
        };
        Mutex::new(diagnostics::init(config).unwrap())
    });
    LOG.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A project whose window finds these reports.
fn project(test: &str, diagnostics: &Diagnostics, reports: &[&str]) -> Project {
    for old in diagnostics.crash_reports().unwrap() {
        fs::remove_file(old).unwrap();
    }
    for report in reports {
        fs::write(diagnostics.folder().join(report), "it crashed").unwrap();
    }
    let crashes = CrashReports {
        open_folder: |folder: &Path| {
            OPENED.with_borrow_mut(|opened| opened.push(folder.into()));
            Ok(())
        },
        ..CrashReports::new(diagnostics.clone())
    };
    let mut project = Project::new(test);
    project.context.insert(crashes.clone());
    project.crashes = Some(crashes);
    project
}

fn has(editor: &Editor, text: &str) -> bool {
    editor.place_of(text).is_ok()
}

#[test]
fn the_command_lists_the_reports_and_opens_their_folder() {
    let log = log();
    let (old, new) = ("window-test-crash-1.txt", "window-test-crash-2.txt");
    let mut project = project("command", &log, &[old, new]);
    let expected = json!({ "folder": log.folder(), "reports": [new, old] });
    assert_eq!(project.run("show-crash-reports", json!({})), expected);
    assert!(opened().is_empty());
    let shown = project.run("show-crash-reports", json!({ "open": true }));
    assert_eq!((shown, opened()), (expected, vec![log.folder().into()]));
}

#[test]
fn a_crash_is_told_once() {
    let log = log();
    let report = "window-test-crash-3.txt";
    let mut project = project("told", &log, &[report]);
    project.open(20, left(10, on("Open folder")), |_, frame, editor| {
        match frame {
            9 => {
                assert!(has(editor, TITLE) && has(editor, report));
                assert!(has(editor, "Nothing was sent to anyone."));
                assert!(opened().is_empty());
                if let Ok(folder) = std::env::var("PICTURES") {
                    save(&picture(editor), &format!("{folder}/crash.png"));
                }
            }
            19 => assert!(!has(editor, TITLE)),
            _ => {}
        }
        assert_eq!(editor.refused(), None);
    });
    assert_eq!(opened(), [log.folder()]);
    project.open(10, Vec::new(), |_, _, editor| assert!(!has(editor, TITLE)));
}

#[test]
fn a_crash_is_told_before_a_project_is_open() {
    let log = log();
    let closes = [left(10, on("Close")), press(10, Key::Escape)];
    for (i, close) in closes.into_iter().enumerate() {
        let report = format!("window-test-crash-{}.txt", i + 4);
        let mut project = project("start", &log, &[&report]);
        project.open_with(None, 20, close, |_, frame, editor| match frame {
            9 => assert!(has(editor, TITLE) && has(editor, &report)),
            19 => assert!(!has(editor, TITLE)),
            _ => {}
        });
        assert!(opened().is_empty());
    }
}

#[test]
fn the_help_menu_opens_the_folder_also_in_another_project() {
    let log = log();
    let mut project = project("help", &log, &[]);
    let input = json!({ "folder": "other", "author": "Ada" });
    project.run("create-project", input);
    let mut events = left(5, on("File"));
    events.extend(left(10, on("Open project")));
    events.extend(left(15, on("other")));
    events.extend(menu(30, "Help", "Show crash reports"));
    project.open(45, events, |_, frame, editor| {
        assert!(!has(editor, TITLE));
        assert_eq!(opened().len(), usize::from(frame == 37), "{frame}");
        assert_eq!(editor.refused(), None);
    });
}
