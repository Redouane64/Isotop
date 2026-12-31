// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Calls commands over the network, as a coding agent does.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;

pub struct Connection {
    pub url: String,
    pub secret: String,
}

impl Connection {
    /// The result that the protocol wraps, and its first text as JSON. Nothing if the
    /// connection is turned off before that.
    pub fn call(&self, command: &str, input: Value) -> Option<(Value, Value)> {
        let mut stream = self.send(command, input)?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).ok()?;
        let (_, body) = answer.split_once("\r\n\r\n")?;
        let body: Value = serde_json::from_str(body).ok()?;
        let result = body["result"].clone();
        let text = result["content"][0]["text"].as_str()?;
        let text = serde_json::from_str(text).unwrap();
        Some((result, text))
    }

    /// Without waiting for the answer.
    pub fn send(&self, command: &str, input: Value) -> Option<TcpStream> {
        let params = json!({ "name": command, "arguments": input });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
        let body = body.to_string();
        let host = self.url.strip_prefix("http://").unwrap();
        let host = host.strip_suffix("/mcp").unwrap();
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\n\
             MCP-Protocol-Version: 2025-11-25\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n{body}",
            self.secret,
            body.len()
        );
        let mut stream = TcpStream::connect(host).ok()?;
        stream.write_all(request.as_bytes()).ok()?;
        Some(stream)
    }
}
