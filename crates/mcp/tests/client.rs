// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Calls a real server as the helper of an agent does, and false ones that answer nonsense.

use commands::{Command, Commands, Context};
use mcp::client::{Address, CallError, attend, send};
use mcp::http::Request;
use mcp::{MAX_CONNECTIONS, MAX_PRESENT, Mcp, Question, Server};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Much longer than anything here takes, and shorter than any limit of a call.
const SOON: Duration = Duration::from_secs(20);

#[derive(Serialize, Deserialize, JsonSchema)]
struct Text {
    /// Any text.
    text: String,
}

fn commands() -> Commands {
    let mut commands = Commands::default();
    let echo = Command::read_only("echo", "Returns its input.", |_, input: Text| Ok(input));
    let long = Command::read_only("long", "Returns a lot.", |_, _: Text| {
        Ok("x".repeat(20_000_000))
    });
    let delete = |_: &mut Context, _: Text| -> Result<Text, _> { panic!("nobody allowed it") };
    let delete = Command::needs_confirmation("delete", "Deletes.", delete);
    for command in [echo, long, delete] {
        commands.register(command).unwrap();
    }
    commands
}

fn start() -> (Server, Address) {
    let server = Mcp.start(String::new()).unwrap();
    let address = Address {
        url: server.url(),
        secret: server.secret().into(),
    };
    (server, address)
}

fn request(message: Value) -> Request {
    Request {
        body: message.to_string().into_bytes(),
        version: Some("2025-11-25".into()),
        method: None,
        name: None,
    }
}

fn call(name: &str) -> Request {
    let params = json!({ "name": name, "arguments": { "text": "hi" } });
    request(json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": params }))
}

/// Lets the server work until the other thread has its answer.
fn serve<T>(server: &mut Server, caller: JoinHandle<T>) -> T {
    while !caller.is_finished() {
        answer_next(server, &mut drop);
    }
    caller.join().unwrap()
}

fn answer_next(server: &mut Server, ask: &mut dyn FnMut(Question)) {
    let context = &mut Context::default();
    server.answer_next(&commands(), context, ask).unwrap();
}

fn wait_for(what: &str, is_true: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_true() {
        assert!(start.elapsed() < SOON, "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_call_gets_its_answer() {
    let (mut server, address) = start();
    let mut ask = |request: Request| {
        let address = address.clone();
        let caller = thread::spawn(move || send(&address, &request)?.answer());
        serve(&mut server, caller)
    };
    let answer = ask(call("echo")).unwrap();
    assert_eq!(answer["id"], 7);
    assert_eq!(answer["result"]["structuredContent"]["text"], "hi");
    let long = ask(call("long")).unwrap();
    let text = long["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.len() > 20_000_000);

    let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert_eq!(ask(request(notification)), Ok(Value::Null));
    // What the server says about a mistake arrives, whatever its status is.
    let mut old = call("echo");
    old.version = Some("1900-01-01".into());
    assert_eq!(ask(old).unwrap()["error"]["code"], -32022);
    let current = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let params = json!({ "name": "echo", "arguments": { "text": "hi" }, "_meta": current });
    let message = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": params });
    let with_headers = Request {
        version: Some("2026-07-28".into()),
        method: Some("tools/call".into()),
        name: Some("echo".into()),
        ..request(message)
    };
    assert_eq!(ask(with_headers).unwrap()["result"]["isError"], false);
}

#[test]
fn nothing_is_reached_with_a_wrong_address() {
    let (server, address) = start();
    let result = |url: &str, secret: &str| {
        let (url, secret) = (url.into(), secret.into());
        send(&Address { url, secret }, &call("echo")).and_then(|sent| sent.answer())
    };
    let not_reached = Err(CallError::NotReached);
    assert_eq!(result(&address.url, &"0".repeat(64)), not_reached);

    let port = address.url.rsplit_once(':').unwrap().1;
    for url in [
        "",
        "http://127.0.0.1:0/mcp",
        &format!("http://localhost:{port}"),
        &format!("http://127.0.0.1:+{port}"),
        &format!("http://127.0.0.1@evil.example:{port}"),
        &format!("https://127.0.0.1:{port}"),
        &format!("{}?", address.url),
    ] {
        assert_eq!(result(url, &address.secret), not_reached, "{url}");
    }
    for secret in ["", "short", &"é".repeat(32), &"\r\n".repeat(32)] {
        assert_eq!(result(&address.url, secret), not_reached, "{secret:?}");
    }
    let mut more_headers = call("echo");
    more_headers.name = Some("echo\r\nOrigin: null".into());
    assert!(send(&address, &more_headers).is_err());

    drop(server);
    assert_eq!(result(&address.url, &address.secret), not_reached);
    assert!(attend(&address, "Claude").is_err());
}

#[test]
fn a_call_that_did_not_run_before_the_server_ended_was_not_reached() {
    let (mut server, address) = start();
    let asked = send(&address, &call("delete")).unwrap();
    let mut question = None;
    while question.is_none() {
        answer_next(&mut server, &mut |new| question = Some(new));
    }
    drop(server);
    assert_eq!(asked.answer(), Err(CallError::NotReached));
}

#[test]
fn cancelling_ends_the_question_and_the_call() {
    let (mut server, address) = start();
    let sent = send(&address, &call("delete")).unwrap();
    let canceller = sent.canceller();
    let caller = thread::spawn(move || sent.answer());
    let mut question = None;
    while question.is_none() {
        answer_next(&mut server, &mut |new| question = Some(new));
    }
    let question = question.unwrap();
    assert!(question.is_open() && !caller.is_finished());
    canceller.cancel();
    let start = Instant::now();
    assert_eq!(caller.join().unwrap(), Err(CallError::Cancelled));
    while question.is_open() {
        answer_next(&mut server, &mut drop);
    }
    assert!(start.elapsed() < SOON);
}

#[test]
fn agents_are_there_until_they_leave() {
    let (server, address) = start();
    let present = server.present();
    assert!(present.names().is_empty());
    let first = attend(&address, "Claude Code").unwrap();
    let second = attend(&address, "Claude Code").unwrap();
    let third = attend(&address, "Other").unwrap();
    assert_eq!(present.names(), ["Claude Code", "Claude Code", "Other"]);
    assert!(!first.is_over());
    drop(second);
    wait_for("it left", || present.names() == ["Claude Code", "Other"]);

    drop(server);
    assert!(present.names().is_empty());
    wait_for("the server is gone", || first.is_over() && third.is_over());
}

#[test]
fn names_are_short_and_harmless() {
    let (server, address) = start();
    let present = server.present();
    let shown = |name: &str| {
        let _here = attend(&address, name).unwrap();
        present.names().pop().unwrap()
    };
    let one_at_a_time = |name: &str| {
        let shown = shown(name);
        wait_for("it left", || present.names().is_empty());
        shown
    };
    let hostile = " a\n\u{1b}[2J\u{202e}\u{200b}\u{2066}\"é\" ";
    assert_eq!(one_at_a_time(hostile), "a[2J\"é\"");
    assert_eq!(one_at_a_time(&"é".repeat(1000)), "é".repeat(40));
    assert_eq!(one_at_a_time("\n\u{202e}"), "unnamed agent");
}

#[test]
fn agents_that_are_there_leave_room_for_calls() {
    let (mut server, address) = start();
    let present = server.present();
    let enter = || attend(&address, "Claude");
    let mut all: Vec<_> = (0..MAX_PRESENT).map(|_| enter().unwrap()).collect();

    let calls = (0..MAX_CONNECTIONS).map(|_| send(&address, &call("echo")).unwrap());
    let calls: Vec<_> = calls.collect();
    let caller = thread::spawn(move || {
        let answers = calls.into_iter().map(|sent| sent.answer());
        answers.filter(Result::is_ok).count()
    });
    assert_eq!(serve(&mut server, caller), MAX_CONNECTIONS);

    assert!(enter().is_err());
    assert_eq!(present.names().len(), MAX_PRESENT);
    all.pop();
    wait_for("it left", || present.names().len() < MAX_PRESENT);
    enter().unwrap();
}

/// What a call gets from a program that writes this and closes the connection.
fn result_of(write: impl FnOnce(&mut TcpStream) + Send + 'static) -> Result<Value, CallError> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = Address {
        url: format!("http://{}/mcp", listener.local_addr().unwrap()),
        secret: "a".repeat(64),
    };
    let request = call("echo");
    let length = request.body.len();
    let other = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        // Closing would discard the answer if some of the request were not read.
        let mut read = Vec::new();
        while !read.windows(4).any(|part| part == b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            read.extend(byte);
        }
        stream.read_exact(&mut vec![0; length]).unwrap();
        write(&mut stream);
    });
    let start = Instant::now();
    let result = send(&address, &request).unwrap().answer();
    assert!(start.elapsed() < SOON);
    other.join().unwrap();
    result
}

#[test]
fn nonsense_is_an_error() {
    let answer = |status: &str, length: &str, body: &str| {
        let text = format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n{body}");
        result_of(move |stream| stream.write_all(text.as_bytes()).unwrap())
    };
    let good = r#"{"jsonrpc":"2.0","id":7,"result":{}}"#;
    let length = good.len().to_string();
    assert!(answer("200 OK", &length, good).is_ok());
    let deep = "[".repeat(100_000);
    for (status, length, body) in [
        ("200 OK", "1000", good),
        ("200 OK", "5", good),
        ("200 OK", "-1", good),
        ("200 OK", "999999999999", good),
        ("200 OK", "99999999999999999999999", good),
        ("200 OK", "", good),
        ("200 OK", "0", ""),
        ("200 OK", "5", "hello"),
        ("200 OK", "100000", &deep),
        ("200 OK", "2", "{}"),
        ("200 OK", "4", "null"),
        ("404 Not Found", "5", "hello"),
        ("2x0", &length, good),
    ] {
        let result = answer(status, length, body);
        assert_eq!(result, Err(CallError::Lost), "{status} {length}");
    }
    for status in ["401 No", "403 No", "503 No"] {
        let result = answer(status, "0", "");
        assert_eq!(result, Err(CallError::NotReached), "{status}");
    }
    assert_eq!(result_of(|_| ()), Err(CallError::Lost));
    // Headers without an end.
    let endless = result_of(|stream| while stream.write_all(&[b'a'; 1000]).is_ok() {});
    assert_eq!(endless, Err(CallError::Lost));
}
