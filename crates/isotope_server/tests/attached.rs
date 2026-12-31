// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Attaches content to the real server program and starts the result.

use programs::{Kind, Look, attach, inspect};
use project::{FolderName, Line, Version};
use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

#[test]
fn the_server_still_runs_with_content_and_finds_it() {
    let server = fs::read(env!("CARGO_BIN_EXE_isotope-server")).unwrap();
    let found = inspect(&server).unwrap();
    assert_eq!(found.kind, Kind::Server);
    assert_eq!(found.engine, env!("CARGO_PKG_VERSION"));

    let look = Look {
        file: &FolderName::new("My server").unwrap(),
        title: &Line::new("My server").unwrap(),
        version: &Version::new("1.0.0").unwrap(),
        author: &Line::new("Somebody").unwrap(),
        icon: None,
    };
    let folder = std::env::temp_dir().join(format!("isotope-attached-{}", std::process::id()));
    let mut program = None;
    for file in attach(&server, &[7; 12_345], &look).unwrap() {
        let path = folder.join(&file.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &file.bytes).unwrap();
        if file.executable {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
            }
            program = Some(path);
        }
    }
    let program = program.unwrap();
    let help = Command::new(&program).arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(help.stdout.starts_with(b"isotope-server"));

    let mut running = Command::new(&program)
        .args(["--listen", "127.0.0.1:0"])
        .current_dir(&folder)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let log = BufReader::new(running.stderr.take().unwrap()).lines();
    let line = log
        .map_while(Result::ok)
        .find(|line| line.contains("a game is attached") || line.contains("listening"));
    running.kill().unwrap();
    running.wait().unwrap();
    fs::remove_dir_all(folder).unwrap();
    let line = line.unwrap();
    assert!(line.contains("bytes=12345"), "{line}");
}
