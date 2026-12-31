// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! People change the examples all the time, and no test may fail because of that.

use std::fs;
use std::path::{Path, PathBuf};

/// It only checks that every map opens.
const ALLOWED: &str = "isotope_editor/tests/program.rs";

fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ending| ending == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn no_other_test_reads_the_examples() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    rust_files(crates, &mut files);
    // In two parts, so that this file does not find itself.
    let path = ["../", "examples"].concat();
    files.retain(|file| fs::read_to_string(file).unwrap().contains(&path));
    assert_eq!(
        files,
        [crates.join(ALLOWED)],
        "use a tiny map in the test, and files from `test-files`"
    );
}
