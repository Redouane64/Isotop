// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Starts a real server program.

use net_api::Transport;
use net_noise::{Guest, ServerKey};
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command, Stdio};

pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// For a program that finds the settings of nobody.
pub fn command(program: &Path, folder: &Path) -> Command {
    let mut command = Command::new(program);
    command.current_dir(folder);
    for variable in [
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
    ] {
        command.env(variable, folder.join("settings"));
    }
    command.env_remove("ISOTOPE_LOG_FOLDER");
    command
}

/// Starts the server and waits until it listens, on a port of its choice.
pub fn start(program: &Path, folder: &Path) -> (Running, SocketAddr) {
    start_with(program, folder, &[])
}

pub fn start_with(program: &Path, folder: &Path, more: &[&str]) -> (Running, SocketAddr) {
    std::fs::create_dir_all(folder).unwrap();
    let child = command(program, folder)
        .args(["--listen", "127.0.0.1:0"])
        .args(more)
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
pub fn connect(folder: &Path, address: SocketAddr) -> Box<dyn Transport> {
    connect_to(&ServerKey::load(folder).unwrap(), address)
}

pub fn connect_to(key: &ServerKey, address: SocketAddr) -> Box<dyn Transport> {
    let socket = net_udp::Udp::bind(([127, 0, 0, 1], 0).into()).unwrap();
    let server = net_api::Server {
        address,
        name: "test",
        fingerprint: Some(&key.fingerprint()),
        folder: None,
    };
    Box::new(Guest::new(Box::new(socket), server).unwrap())
}
