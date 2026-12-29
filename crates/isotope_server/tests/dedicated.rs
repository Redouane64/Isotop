// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Starts the real server program and joins it over UDP.

use game_client::session::Session;
use physics_api::Command as Input;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn two_players_meet_on_the_dedicated_server() {
    let folder = std::env::temp_dir().join(format!("isotope-server-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_isotope-server"))
        .args(["--listen", "127.0.0.1:0"])
        .current_dir(&folder)
        .stderr(Stdio::piped())
        .spawn();
    let mut server = Running(child.unwrap());
    let mut log = BufReader::new(server.0.stderr.take().unwrap()).lines();
    let port: u16 = log
        .find_map(|line| {
            let line = line.unwrap();
            Some(
                line.split_once("listening port=")?
                    .1
                    .trim()
                    .parse()
                    .unwrap(),
            )
        })
        .unwrap();
    // Keep reading, or the server would stop at a full pipe.
    std::thread::spawn(move || log.for_each(drop));

    let session = || {
        let load_map = |name: &str| {
            let file = content::map(name).unwrap();
            Ok(((map_text::FORMAT.parse)(file)?, game_shared::checksum(file)))
        };
        let transport = net_udp::Udp::bind(([127, 0, 0, 1], 0).into()).unwrap();
        let server = ([127, 0, 0, 1], port).into();
        Session::new(
            Box::new(transport),
            server,
            physics_classic::BACKEND,
            Box::new(load_map),
        )
        .unwrap()
    };
    let (mut a, mut b) = (session(), session());
    let start = Instant::now();
    let walk = Input {
        forward: 127,
        yaw: 0.3,
        ..Input::default()
    };
    let mut met = false;
    while !met && start.elapsed() < Duration::from_secs(20) {
        let now = start.elapsed();
        a.update(now, walk).unwrap();
        b.update(now, Input::default()).unwrap();
        let first = a.player().map(|p| p.position);
        met = first.is_some_and(|first| {
            let seen = b.figures(now);
            first.x > -4.0 && seen.iter().any(|f| f.position.x > -4.0)
        });
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(server);
    std::fs::remove_dir_all(folder).unwrap();
    assert!(met, "the second player never saw the first one walk");
}

#[test]
fn a_mistake_in_a_project_is_explained() {
    let parent = std::env::temp_dir().join(format!("isotope-wrong-{}", std::process::id()));
    std::fs::create_dir_all(&parent).unwrap();
    let new = project::NewProject {
        folder: project::FolderName::new("game").unwrap(),
        name: project::Line::new("Game").unwrap(),
        author: project::Line::new("Ada").unwrap(),
        license: project::Line::new("MIT").unwrap(),
    };
    project::create(&parent, &new).unwrap();
    for (map, message) in [
        ("isotope-map 1\n\nbax", "unknown statement \"bax\""),
        (
            "isotope-map 1\nbox min -1 -1 -1 max 1 1 0 texture a\nspawn at 0 0 -0.1",
            "a player who appears at this spawn is stuck in a shape",
        ),
    ] {
        std::fs::write(parent.join("game/maps/start.map"), map).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_isotope-server"))
            .args(["--project", "game", "--listen", "127.0.0.1:0"])
            .current_dir(&parent)
            .output()
            .unwrap();
        assert!(!output.status.success());
        let errors = String::from_utf8_lossy(&output.stderr);
        let last = errors.lines().last().unwrap();
        assert_eq!(last, format!("maps/start.map, line 3: {message}"));
    }
    std::fs::remove_dir_all(parent).unwrap();
}
