// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reads the log of the whole program, so this is the only test here.

use mcp::Mcp;
use serde_json::Value;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn refused_requests_are_one_line_without_the_secret() {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .init();
    let server = Mcp.start(String::new()).unwrap();
    let url = server.url();
    let host = url.trim_start_matches("http://").trim_end_matches("/mcp");
    let secret = server.secret().to_string();
    for _ in 0..50 {
        let mut stream = TcpStream::connect(host).unwrap();
        let request = format!(
            "POST /{secret} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {secret}\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 404 "), "{answer}");
    }
    drop(server);
    let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(!text.contains(&secret));
    let lines = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let refused: Vec<_> = lines
        .map(|line| line["fields"].clone())
        .filter(|fields| !fields["status"].is_null())
        .collect();
    assert_eq!(refused.len(), 1, "{text}");
    assert_eq!(refused[0]["status"], 404);
    assert_eq!(refused[0]["count"], 50);
}
