// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What arrives at the connection for coding agents.

use crate::{Shape, Target};
use commands::{Command, Commands, Context};
use mcp::client;
use mcp::http::{self, Guard, Request};
use mcp::presence;
use mcp::protocol;
use mcp::question::Permission;
use mcp::stdio::{self, Line};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

const LIST: &str = r#"{ "jsonrpc" : "2.0" , "id" : 1 , "method" : "tools/list" }"#;
const CALL: &str = r#"{ "jsonrpc" : "2.0" , "id" : "a" , "method" : "tools/call" ,
"params" : { "name" : "echo" , "arguments" : { "text" : "hi" } ,
"_meta" : { "io.modelcontextprotocol/protocolVersion" : "2026-07-28" ,
"io.modelcontextprotocol/clientCapabilities" : { } } } }"#;
const RISKY: &str = r#"{ "jsonrpc" : "2.0" , "id" : 1 , "method" : "tools/call" ,
"params" : { "name" : "delete" , "arguments" : { "text" : "hi" } } }"#;
const HELLO: &str = r#"{ "jsonrpc" : "2.0" , "id" : 1 , "method" : "initialize" ,
"params" : { "protocolVersion" : "2025-11-25" , "capabilities" : { } } }"#;
const NOTIFICATION: &str = r#"{ "jsonrpc" : "2.0" , "method" : "notifications/initialized" }"#;
const CANCELLED: &str = r#"{ "jsonrpc" : "2.0" , "method" : "notifications/cancelled" ,
"params" : { "requestId" : 1 } }"#;
const NAME: &str = r#"{ "name" : "Claude Code" }"#;

fn guard() -> Guard {
    Guard::new(SocketAddr::from((Ipv4Addr::LOCALHOST, 5000)), "secret")
}

/// Before anybody has shown a secret, so this is what everybody can reach.
pub const HTTP: Target = Target {
    name: "mcp_http",
    readers: &[
        "mcp::http::read",
        "mcp::http::read_head",
        "mcp::http::read_body",
    ],
    shape: Shape::Text(&[
        "Host:",
        "Origin:",
        "Authorization:",
        "Bearer",
        "secret",
        "Content-Length:",
        "Transfer-Encoding:",
        "chunked",
        "18446744073709551616",
        "1114113",
        "-1",
        "+1",
        "HTTP/1.1\r",
        "\r",
        "\0",
        "é",
    ]),
    seeds: || {
        let request = |path: &str, more: &str, body: &str| {
            let length = body.len();
            let head = format!(
                "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nAuthorization: Bearer secret\r\n\
                 Content-Type: application/json\r\n{more}Content-Length: {length}\r\n\r\n{body}"
            );
            head.into_bytes()
        };
        let headers = "MCP-Protocol-Version: 2026-07-28\r\nMcp-Method: tools/call\r\n\
            Mcp-Name: echo\r\n";
        vec![
            request("/mcp", "", LIST),
            request("/mcp", headers, CALL),
            request("/present", "", NAME),
        ]
    },
    max_len: 1_200_000,
    max_memory: 8 << 20,
    max_time: Duration::from_secs(10),
    run: |input| match http::read(input, &guard()) {
        Ok((_, request)) => {
            assert!(request.body.len() <= http::MAX_BODY);
            let has = |text: &[u8]| input.windows(text.len()).any(|part| part == text);
            assert!(has(b"Bearer secret") && has(b"127.0.0.1:5000"));
            true
        }
        Err(refused) => {
            assert!((400..500).contains(&refused.status));
            false
        }
    },
};

/// Another program can be where the editor was.
pub const ANSWER: Target = Target {
    name: "mcp_answer",
    readers: &["mcp::client::read_answer", "mcp::http::read_answer"],
    shape: Shape::Text(&[
        "HTTP/1.1",
        "202",
        "503",
        "Content-Length:",
        "18446744073709551616",
        "268435457",
        "-1",
        "\r",
        "\0",
        "é",
        "{",
        "}",
        "[",
        "\"error\"",
        "\"result\"",
        "null",
    ]),
    seeds: || {
        let answer = |status, body: &str| {
            let mut bytes = Vec::new();
            http::write(&mut bytes, status, body).unwrap();
            bytes
        };
        vec![
            answer(200, r#"{ "jsonrpc" : "2.0" , "id" : 1 , "result" : { } }"#),
            answer(
                400,
                &protocol::error(None, protocol::INVALID_REQUEST, "no", None),
            ),
            answer(202, ""),
        ]
    },
    max_len: 1_200_000,
    max_memory: 256 << 20,
    max_time: Duration::from_secs(10),
    run: |input| match client::read_answer(input) {
        Ok(message) => {
            let is_done = message["result"].is_null() || message.get("error").is_none();
            assert!(message.is_null() || (message["jsonrpc"] == "2.0" && is_done));
            true
        }
        Err(_) => false,
    },
};

/// What the person sees of an agent that is there.
pub const AGENT_NAME: Target = Target {
    name: "mcp_name",
    readers: &["mcp::presence::read_name"],
    shape: Shape::Text(&[
        "{", "}", "\"name\"", ":", "null", "\\u202e", "\\n", "\u{202e}", "\u{301}", "é",
    ]),
    seeds: || vec![NAME.into()],
    max_len: 1_200_000,
    max_memory: 256 << 20,
    max_time: Duration::from_secs(10),
    run: |input| match presence::read_name(input) {
        Some(name) => {
            assert!((1..=presence::MAX_NAME).contains(&name.chars().count()));
            assert!(!name.contains(|c: char| c.is_control() || c == '\u{202e}'));
            true
        }
        None => false,
    },
};

#[derive(Serialize, Deserialize, JsonSchema)]
struct Text {
    /// Any text.
    text: String,
}

/// The version of the protocol and the other headers come first, a line each.
pub const MESSAGE: Target = Target {
    name: "mcp_message",
    readers: &["mcp::protocol::read"],
    shape: Shape::Text(&[
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "null",
        "1.5",
        "-1",
        "18446744073709551616",
        "\"id\"",
        "\"params\"",
        "\"_meta\"",
        "\"cursor\"",
        "\"delete\"",
        "\"ping\"",
        "\"server/discover\"",
        "2025-06-18",
        "=?base64?ZWNobw==?=",
        "=?base64?",
        "\"\\ud800\"",
    ]),
    seeds: || {
        let older = "2025-11-25\n\n\n";
        vec![
            format!("{older}{LIST}").into(),
            format!("2026-07-28\ntools/call\necho\n{CALL}").into(),
            format!("{older}{HELLO}").into(),
            format!("{older}{NOTIFICATION}").into(),
            format!("{older}{CANCELLED}").into(),
            format!("{older}{RISKY}").into(),
        ]
    },
    max_len: 1_200_000,
    max_memory: 256 << 20,
    max_time: Duration::from_secs(10),
    run: answer,
};

fn answer(input: &[u8]) -> bool {
    let mut parts = input.splitn(4, |byte| *byte == b'\n');
    let mut header = || {
        let text = String::from_utf8_lossy(parts.next().unwrap_or_default());
        Some(text.into_owned()).filter(|text| !text.is_empty())
    };
    let (version, method, name) = (header(), header(), header());
    let request = Request {
        body: parts.next().unwrap_or_default().into(),
        version,
        method,
        name,
    };
    is_done(&request, &commands())
}

fn commands() -> Commands {
    let mut commands = Commands::default();
    let echo = Command::read_only("echo", "Returns its input.", |_, input: Text| Ok(input));
    let delete = |_: &mut Context, _: Text| -> Result<Text, _> { panic!("nobody confirmed it") };
    let delete = Command::needs_confirmation("delete", "Deletes.", delete);
    commands.register(echo).unwrap();
    commands.register(delete).unwrap();
    commands
}

/// Checks the answer, and whether it is a result.
fn is_done(request: &Request, commands: &Commands) -> bool {
    let context = &mut Context::default();
    let reply = protocol::answer(request, Permission::Unasked, "", commands, context);
    assert!(!reply.crashed);
    // What the person sees of it.
    for line in reply.wanted.iter().flat_map(|wanted| &wanted.input) {
        assert!(!line.contains(char::is_control) && line.len() < 3000);
    }
    if reply.status == 202 {
        assert!(reply.body.is_empty());
        return true;
    }
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(body["jsonrpc"], "2.0");
    let done = body["result"].is_object();
    assert!(done != body["error"]["code"].is_i64(), "{body}");
    assert!(!done || (reply.status == 200 && !body["id"].is_null()));
    done
}

/// What an agent writes to the standard input of its helper.
pub const LINES: Target = Target {
    name: "mcp_lines",
    readers: &["mcp::stdio::read", "mcp::stdio::to_request"],
    shape: MESSAGE.shape,
    seeds: || {
        let line = |message: &str| message.replace('\n', " ");
        let (call, hello) = (line(CALL), line(HELLO));
        vec![
            format!("{call}\n").into(),
            format!("{hello}\r\n\n{NOTIFICATION}\r\n{LIST}").into(),
        ]
    },
    max_len: 1_200_000,
    max_memory: 256 << 20,
    max_time: Duration::from_secs(10),
    run: |mut input| {
        let commands = commands();
        let (mut count, mut done) = (0, false);
        while let Some(line) = stdio::read(&mut input).unwrap() {
            let Line::Message(message) = line else {
                continue;
            };
            assert!(message.len() <= http::MAX_BODY && !message.contains(&b'\n'));
            count += 1;
            // Answers to a million tiny messages would only take long.
            if count > 100 {
                continue;
            }
            let request = stdio::to_request(message, Some("2025-11-25"));
            let headers = [&request.version, &request.method, &request.name];
            for header in headers.into_iter().flatten() {
                assert!(header.bytes().all(|byte| byte.is_ascii_graphic()));
            }
            done |= is_done(&request, &commands);
        }
        done
    },
};
