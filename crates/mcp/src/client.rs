// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Calls a [`Server`](crate::Server) from another process, for the helper of an agent.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::http::{self, Purpose, Request};
use crate::{ANSWER_TIME, TRANSFER_TIME, Timed};

const CONNECT_TIME: Duration = Duration::from_secs(2);
/// So long that the server gives up first, and can say why.
const WAIT_TIME: Duration = ANSWER_TIME.saturating_add(TRANSFER_TIME.saturating_mul(2));

/// Between two looks for an answer.
const LOOK_TIME: Duration = Duration::from_millis(5);

/// Where a server is, and what lets an agent in. It must not get into a log.
#[derive(Clone, PartialEq)]
pub struct Address {
    pub url: String,
    pub secret: String,
}

#[derive(Debug, PartialEq)]
pub enum CallError {
    /// Nothing is there, or it did not let the request in. Nothing ran.
    NotReached,
    /// It is gone or answered nonsense. The command may have run.
    Lost,
    /// No answer came in time. The command may still finish.
    TooLong,
    Cancelled,
}

/// A request that waits for its answer. Dropping it withdraws the request.
pub struct Sent {
    line: Arc<Line>,
    /// Otherwise the server can't have run it.
    is_complete: bool,
}

/// Lets another thread withdraw a request.
#[derive(Clone)]
pub struct Canceller(Arc<Line>);

struct Line {
    stream: TcpStream,
    is_cancelled: AtomicBool,
}

/// The address can come from a file that something else wrote, so only this computer is
/// accepted, and nothing that would add a header.
fn place(address: &Address) -> Option<SocketAddr> {
    let port = address.url.rsplit(':').next()?.strip_suffix("/mcp")?;
    let place = SocketAddr::from((Ipv4Addr::LOCALHOST, port.parse().ok()?));
    let is_secret =
        address.secret.len() == 64 && address.secret.bytes().all(|b| b.is_ascii_hexdigit());
    let is_ours = address.url == format!("http://{place}/mcp") && place.port() != 0;
    (is_ours && is_secret).then_some(place)
}

/// Returns the connection, and whether all of the request left. If not, the server may still
/// have said why.
fn post(address: &Address, purpose: Purpose, request: &Request) -> io::Result<(TcpStream, bool)> {
    let invalid = |why| io::Error::new(ErrorKind::InvalidInput, why);
    let place = place(address).ok_or_else(|| invalid("this is not the address of a server"))?;
    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {place}\r\nAuthorization: Bearer {}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n",
        purpose.path(),
        address.secret,
        request.body.len()
    );
    for (name, value) in [
        ("MCP-Protocol-Version", &request.version),
        ("Mcp-Method", &request.method),
        ("Mcp-Name", &request.name),
    ] {
        let Some(value) = value else { continue };
        if value.contains(char::is_control) {
            return Err(invalid("a header has control characters"));
        }
        head += &format!("{name}: {value}\r\n");
    }
    let bytes = [head.as_bytes(), b"\r\n", &request.body].concat();
    let stream = TcpStream::connect_timeout(&place, CONNECT_TIME)?;
    let mut timed = Timed {
        stream: &stream,
        until: Instant::now() + TRANSFER_TIME,
    };
    let is_complete = timed.write_all(&bytes).is_ok();
    Ok((stream, is_complete))
}

pub fn send(address: &Address, request: &Request) -> Result<Sent, CallError> {
    let sent = post(address, Purpose::Message, request);
    let (stream, is_complete) = sent.map_err(|_| CallError::NotReached)?;
    let line = Line {
        stream,
        is_cancelled: AtomicBool::new(false),
    };
    Ok(Sent {
        line: Arc::new(line),
        is_complete,
    })
}

impl Sent {
    pub fn canceller(&self) -> Canceller {
        Canceller(self.line.clone())
    }

    /// The message of the server, which can be an error of the protocol, and then may have no
    /// id. `Null` for a notification, which gets no answer.
    pub fn answer(self) -> Result<Value, CallError> {
        let answer = match self.line.stream.set_nonblocking(true) {
            Ok(()) => read_answer(Patient {
                line: &self.line,
                until: Instant::now() + WAIT_TIME,
            }),
            Err(_) => Err(CallError::Lost),
        };
        if self.line.is_cancelled.load(Ordering::Acquire) {
            return Err(CallError::Cancelled);
        }
        answer.map_err(|error| match self.is_complete {
            true => error,
            false => CallError::NotReached,
        })
    }
}

/// Reads until it is cancelled. On Windows, closing the connection from another thread does
/// not always end a read that waits, and then it would take two more minutes.
struct Patient<'a> {
    line: &'a Line,
    until: Instant,
}

impl Read for Patient<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.line.is_cancelled.load(Ordering::Acquire) {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            match (&self.line.stream).read(buffer) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                read => return read,
            }
            if Instant::now() >= self.until {
                return Err(ErrorKind::TimedOut.into());
            }
            thread::sleep(LOOK_TIME);
        }
    }
}

impl Drop for Sent {
    fn drop(&mut self) {
        // A canceller can keep the connection open otherwise.
        let _ = self.line.stream.shutdown(Shutdown::Both);
    }
}

impl Canceller {
    /// The server then notices that nobody waits any more.
    pub fn cancel(&self) {
        self.0.is_cancelled.store(true, Ordering::Release);
        let _ = self.0.stream.shutdown(Shutdown::Both);
    }
}

/// `stream` must give up by itself after some time.
pub fn read_answer(stream: impl Read) -> Result<Value, CallError> {
    let (status, body) = http::read_answer(stream).map_err(|error| match error.kind() {
        // Systems disagree on which one it is.
        ErrorKind::TimedOut | ErrorKind::WouldBlock => CallError::TooLong,
        _ => CallError::Lost,
    })?;
    match status {
        // The server says 503 only for commands that did not run.
        401 | 403 | 503 => return Err(CallError::NotReached),
        202 if body.is_empty() => return Ok(Value::Null),
        _ => {}
    }
    let message: Value = serde_json::from_slice(&body).map_err(|_| CallError::Lost)?;
    let has = |name| message.get(name).is_some();
    match message["jsonrpc"] == "2.0" && has("result") != has("error") {
        true => Ok(message),
        false => Err(CallError::Lost),
    }
}

/// Says that an agent with this name is there, until it is dropped.
pub struct Attendance(TcpStream);

pub fn attend(address: &Address, name: &str) -> io::Result<Attendance> {
    let request = Request {
        body: json!({ "name": name }).to_string().into_bytes(),
        version: None,
        method: None,
        name: None,
    };
    let (stream, _) = post(address, Purpose::Presence, &request)?;
    let (status, _) = http::read_answer(Timed {
        stream: &stream,
        until: Instant::now() + TRANSFER_TIME,
    })?;
    if status != 200 {
        return Err(io::Error::other(format!("the server answered {status}")));
    }
    stream.set_nonblocking(true)?;
    Ok(Attendance(stream))
}

impl Attendance {
    /// Whether the server is gone.
    pub fn is_over(&self) -> bool {
        // It sends nothing more, so anything but silence is the end.
        let peeked = self.0.peek(&mut [0]);
        !matches!(peeked, Err(error) if error.kind() == ErrorKind::WouldBlock)
    }
}
