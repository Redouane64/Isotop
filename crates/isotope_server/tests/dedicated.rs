// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Starts the real server program and joins it over UDP.

use game_client::session::{Session, SessionError};
use game_shared::protocol::{Given, MAX_COMMANDS, Moment, ToClient, ToServer};
use net_api::{MAX_PACKET, Transport};
use net_noise::{Guest, ServerKey};
use physics_api::Command as Input;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, UdpSocket};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts the server and waits until it listens, on a port of its choice.
fn start(folder: &Path) -> (Running, SocketAddr) {
    std::fs::create_dir_all(folder).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_isotope-server"))
        .args(["--listen", "127.0.0.1:0"])
        .current_dir(folder)
        .stderr(Stdio::piped())
        .spawn();
    let mut server = Running(child.unwrap());
    let mut log = BufReader::new(server.0.stderr.take().unwrap()).lines();
    let port: u16 = log
        .find_map(|line| {
            let line = line.unwrap();
            let (_, port) = line.split_once("listening port=")?;
            Some(port.trim().parse().unwrap())
        })
        .unwrap();
    // Keep reading, or the server would stop at a full pipe.
    std::thread::spawn(move || log.for_each(drop));
    (server, ([127, 0, 0, 1], port).into())
}

/// A connection of a player who knows the key of the server in this folder.
fn connect(folder: &Path, address: SocketAddr) -> Box<dyn Transport> {
    connect_to(&ServerKey::load(folder).unwrap(), address)
}

fn connect_to(key: &ServerKey, address: SocketAddr) -> Box<dyn Transport> {
    let socket = net_udp::Udp::bind(([127, 0, 0, 1], 0).into()).unwrap();
    let server = net_api::Server {
        address,
        name: "test",
        fingerprint: Some(&key.fingerprint()),
        folder: None,
    };
    Box::new(Guest::new(Box::new(socket), server).unwrap())
}

#[test]
fn two_players_meet_on_the_dedicated_server() {
    let folder = std::env::temp_dir().join(format!("isotope-server-{}", std::process::id()));
    let (server, address) = start(&folder);

    let session = || {
        let load_map = |name: &str| {
            let file = content::map(name).unwrap();
            Ok(((map_text::FORMAT.parse)(file)?, game_shared::checksum(file)))
        };
        Session::new(
            connect(&folder, address),
            address,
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
fn a_player_does_not_join_a_server_with_another_key() {
    let folder = std::env::temp_dir().join(format!("isotope-false-{}", std::process::id()));
    let (server, address) = start(&folder);
    let mut session = Session::new(
        connect_to(&ServerKey::random().unwrap(), address),
        address,
        physics_classic::BACKEND,
        Box::new(|_| panic!("it must not get this far")),
    )
    .unwrap();
    let start = Instant::now();
    let error = loop {
        if let Err(error) = session.update(start.elapsed(), Input::default()) {
            break error;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    drop(server);
    std::fs::remove_dir_all(folder).unwrap();
    assert!(matches!(error, SessionError::Untrusted(_)), "{error}");
}

/// `abuse.rs` in `game_server` checks more, and with a strict clock, but without
/// real sockets. How fast this one goes depends on the computer, so it ends when
/// enough has happened, and only fails if that takes much too long.
#[test]
fn a_flood_over_udp_does_not_interrupt_a_player() {
    const PER_SECOND: u32 = 100_000;
    /// Four seconds' worth.
    const JUNK: u32 = 4 * PER_SECOND;
    /// What the server sends in four seconds.
    const SNAPSHOTS: u32 = 120;
    /// Slower than this is not a flood: the system could keep it all for a tick.
    const DEADLINE: Duration = Duration::from_secs(20);
    let folder = std::env::temp_dir().join(format!("isotope-flood-{}", std::process::id()));
    let (server, address) = start(&folder);
    let over = Arc::new(AtomicBool::new(false));
    let stop = over.clone();
    let flood = move || {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let start = Instant::now();
        let mut sent = 0u32;
        while start.elapsed() < DEADLINE && !(sent >= JUNK && stop.load(Relaxed)) {
            while f64::from(sent) < start.elapsed().as_secs_f64() * f64::from(PER_SECOND) {
                // Only packets that did not fit in the system's queue fail.
                let _ = socket.send_to(&[sent as u8; 64], address);
                sent += 1;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        sent
    };
    let flood = std::thread::spawn(flood);

    let mut player = connect(&folder, address);
    let (mut token, mut session, mut last) = (None, None, 0);
    let (mut snapshots, mut on_time) = (0, 0);
    while !flood.is_finished() {
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = player.receive(&mut buffer).unwrap() {
            if size == 0 {
                continue; // A part of the handshake.
            }
            match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Challenge { token: t, .. } => token = Some(t),
                ToClient::Welcome { session: s, .. } => session = Some(s),
                ToClient::Snapshot { snapshot, .. } => {
                    snapshots += 1;
                    // The commands arrive too, less than half a second late.
                    on_time += u32::from(snapshot.command > 0 && last - snapshot.command < 30);
                }
                other => panic!("{other:?}"),
            }
        }
        over.store(on_time >= SNAPSHOTS, Relaxed);
        let message = match (session, token) {
            (Some(session), _) => {
                last += 1;
                let commands = vec![
                    Given {
                        command: Input::default(),
                        view: Moment::default(),
                    };
                    MAX_COMMANDS.min(last as usize)
                ];
                ToServer::Input {
                    session,
                    last,
                    commands,
                }
            }
            (None, Some(token)) => ToServer::Join { nonce: 1, token },
            (None, None) => ToServer::Hello { nonce: 1 },
        };
        player.send(address, &message.encode()).unwrap();
        std::thread::sleep(Duration::from_millis(17));
    }
    let sent = flood.join().unwrap();
    drop(server);
    std::fs::remove_dir_all(folder).unwrap();
    println!("{sent} junk packets, {on_time} of {snapshots} snapshots on time");
    assert!(sent >= JUNK, "too slow to test this: {sent}");
    assert!(on_time >= SNAPSHOTS, "{on_time} of {snapshots}");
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

#[test]
fn the_licenses_of_what_the_program_contains_are_shown() {
    let output = Command::new(env!("CARGO_BIN_EXE_isotope-server"))
        .arg("--licenses")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    for part in ["curve25519-dalek", "Lua.org, PUC-Rio"] {
        assert!(text.contains(part), "{part}");
    }
}
