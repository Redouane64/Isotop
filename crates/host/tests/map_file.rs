// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

#![cfg(unix)]

use std::fs::File;
use std::process::Command;

/// The file is as large as its name says, but takes no space on the disk.
/// Windows would fill it with zeros.
#[test]
fn a_map_file_larger_than_memory_is_refused() {
    let directory = std::env::temp_dir().join(format!("isotope-map-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let map = directory.join("terabyte.map");
    File::create(&map).unwrap().set_len(1 << 40).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_host"))
        .args(["soft", "out.png", "terabyte.map"])
        .current_dir(&directory)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&directory).unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains("the file is too large"), "{errors}");
}
