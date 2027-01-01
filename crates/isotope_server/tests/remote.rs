// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Administers a server with the real program, over UDP.

use game_server::{Config, Server};
use net_noise::{Host, ServerKey};
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_isotope-server");

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("isotope-remote-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("password"), "open sesame\nnot this\n").unwrap();
        std::fs::write(folder.join("wrong"), "open says me").unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs this with the address and the fingerprint of a server that repeats every order.
/// Returns the orders.
fn with_server(test: impl FnOnce(SocketAddr, &str)) -> Vec<String> {
    let socket = net_udp::Udp::bind(([127, 0, 0, 1], 0).into()).unwrap();
    let address = net_api::Transport::address(&socket).unwrap();
    let key = ServerKey::random().unwrap();
    let fingerprint = key.fingerprint();
    let is_over = AtomicBool::new(false);
    /// Ends the server also if the test fails.
    struct End<'a>(&'a AtomicBool);
    impl Drop for End<'_> {
        fn drop(&mut self) {
            self.0.store(true, Relaxed);
        }
    }
    let serve = || {
        let start = Instant::now();
        let host = Host::new(Box::new(socket), key, Box::new(move || start.elapsed())).unwrap();
        let map = b"isotope-map 1\nbox min -9 -9 -1 max 9 9 0 texture a\nspawn at 0 0 0";
        let config = Config {
            map: &map_text::parse(map).unwrap(),
            map_name: "test".into(),
            map_checksum: 0,
            max_players: 1,
            entity_types: Default::default(),
        };
        let mut server = Server::new(Box::new(host), physics_classic::BACKEND, config).unwrap();
        server.set_administration_password(Some("open sesame"));
        let mut done = Vec::new();
        while !is_over.load(Relaxed) {
            let wait = server.update(start.elapsed());
            for order in server.take_orders() {
                server.answer_order(order.id, &format!("did: {}", order.text));
                done.push(order.text);
            }
            std::thread::sleep(wait);
        }
        done
    };
    std::thread::scope(|scope| {
        let server = scope.spawn(serve);
        let end = End(&is_over);
        test(address, &fingerprint);
        drop(end);
        server.join().unwrap()
    })
}

fn administer(folder: &Path, server: &str, arguments: &[&str], input: &str) -> Output {
    let mut command = Command::new(PROGRAM);
    // Where it remembers servers, on each system.
    for variable in ["XDG_CONFIG_HOME", "HOME", "APPDATA"] {
        command.env(variable, folder.join("settings"));
    }
    let program = command
        .current_dir(folder)
        .args(["--administer", server])
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut program = program.unwrap();
    // A program that stops at once does not read it.
    let _ = program.stdin.take().unwrap().write_all(input.as_bytes());
    program.wait_with_output().unwrap()
}

/// What it printed, or the problem.
fn result(output: Output) -> Result<String, String> {
    match output.status.success() {
        true => Ok(String::from_utf8(output.stdout).unwrap()),
        false => {
            assert_eq!(output.status.code(), Some(1));
            assert!(output.stdout.is_empty());
            Err(String::from_utf8(output.stderr).unwrap())
        }
    }
}

#[test]
fn whoever_runs_a_server_can_send_it_commands() {
    let folder = Folder::new("commands");
    let orders = with_server(|address, fingerprint| {
        let known = format!("{address}#{fingerprint}");
        let with_password = ["--password-file", "password"];
        let ask = |server: &str, command: &[&str], input| {
            let arguments = [&with_password[..], command].concat();
            result(administer(&folder.0, server, &arguments, input))
        };
        let answer = ask(&known, &["kick", "some one"], "").unwrap();
        assert_eq!(answer, "did: kick \"some one\"\n");
        // Now the address is enough.
        let answer = ask(&address.to_string(), &[], "one\n\n two \r\nthree").unwrap();
        assert_eq!(answer, "did: one\ndid: two\ndid: three\n");

        let wrong = ["--password-file", "wrong", "stop"];
        let problem = result(administer(&folder.0, &known, &wrong, "")).unwrap_err();
        assert_eq!(problem, "the password is wrong\n");
    });
    assert_eq!(orders, ["kick \"some one\"", "one", "two", "three"]);
}

#[test]
fn the_password_does_not_go_to_a_false_server() {
    let folder = Folder::new("false");
    let orders = with_server(|address, _| {
        let arguments = ["--password-file", "password", "stop"];
        let ask = |server: &str| administer(&folder.0, server, &arguments, "");
        let problem = result(ask(&address.to_string())).unwrap_err();
        assert!(problem.contains("is not a known server"), "{problem}");
        let another = ServerKey::random().unwrap().fingerprint();
        let problem = result(ask(&format!("{address}#{another}"))).unwrap_err();
        assert!(problem.contains("false server"), "{problem}");
    });
    assert!(orders.is_empty());
}

#[test]
fn without_a_terminal_the_password_needs_a_file() {
    let folder = Folder::new("terminal");
    let server = format!("127.0.0.1:9#{}", "1".repeat(32));
    let problem = result(administer(&folder.0, &server, &["stop"], "open sesame\n")).unwrap_err();
    assert!(problem.contains("--password-file"), "{problem}");
    let started = Instant::now();
    let arguments = ["--password-file", "password", "stop"];
    let problem = result(administer(&folder.0, &server, &arguments, "")).unwrap_err();
    assert_eq!(problem, "the server does not answer\n");
    assert!(started.elapsed() > Duration::from_secs(9));
}
