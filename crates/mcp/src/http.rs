// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The little of HTTP/1.1 that MCP needs: one POST with a body of known length
//! for each connection. Nothing after the headers is looked at before the caller
//! has shown the secret.

use std::io::{self, ErrorKind, Read, Write};
use std::net::SocketAddr;

const MAX_HEAD: usize = 16 * 1024;
const MAX_HEADERS: usize = 64;
/// The largest input of a command, and what a client puts around it.
pub const MAX_BODY: usize = commands::MAX_BYTES + 64 * 1024;
/// The largest answer: a few large pictures, which are a third longer as text.
pub const MAX_ANSWER: usize = 256 * 1024 * 1024;

/// What a request is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    /// It is a message of MCP.
    Message,
    /// An agent says that it is there, for as long as the connection is open.
    Presence,
}

impl Purpose {
    pub fn path(self) -> &'static str {
        match self {
            Self::Message => "/mcp",
            Self::Presence => "/present",
        }
    }
}

/// Whom to let in.
pub struct Guard {
    host: String,
    authorization: String,
}

/// What an agent sent, after the checks of this module.
pub struct Request {
    pub body: Vec<u8>,
    /// `MCP-Protocol-Version`
    pub version: Option<String>,
    /// `Mcp-Method`
    pub method: Option<String>,
    /// `Mcp-Name`
    pub name: Option<String>,
}

/// A request that gets no further than HTTP.
#[derive(Debug, PartialEq)]
pub struct Refused {
    pub status: u16,
    pub why: &'static str,
}

fn refuse<T>(status: u16, why: &'static str) -> Result<T, Refused> {
    Err(Refused { status, why })
}

impl Guard {
    pub fn new(address: SocketAddr, secret: &str) -> Self {
        Self {
            host: address.to_string(),
            authorization: format!("Bearer {secret}"),
        }
    }

    /// A web page can make a browser send requests here. The browser adds the
    /// page's `Origin`, and no agent sends one. A page that points its own name
    /// at this computer still sends that name as the `Host`. Neither gets an
    /// answer that would let its page read anything.
    fn check(&self, headers: &Headers) -> Result<(), Refused> {
        if headers.get("host")? != Some(&self.host) {
            return refuse(403, "the Host header is not this server's address");
        }
        if headers.get("origin")?.is_some() {
            return refuse(403, "web pages can't use this server");
        }
        let given = headers.get("authorization")?.unwrap_or_default();
        if !same(given.as_bytes(), self.authorization.as_bytes()) {
            return refuse(401, "the secret of this session is missing or wrong");
        }
        Ok(())
    }
}

/// Takes as long wherever the first difference is, so that the time tells
/// nothing about the secret.
fn same(a: &[u8], b: &[u8]) -> bool {
    let differences = a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b));
    a.len() == b.len() && std::hint::black_box(differences) == 0
}

struct Headers<'a>(&'a [httparse::Header<'a>]);

impl<'a> Headers<'a> {
    /// Refuses a header that is there twice, because programs disagree on which
    /// one counts.
    fn get(&self, name: &str) -> Result<Option<&'a str>, Refused> {
        let mut found = self
            .0
            .iter()
            .filter(|header| header.name.eq_ignore_ascii_case(name));
        let Some(header) = found.next() else {
            return Ok(None);
        };
        match std::str::from_utf8(header.value) {
            Ok(value) if found.next().is_none() => Ok(Some(value)),
            _ => refuse(400, "a header is repeated or not text"),
        }
    }

    fn owned(&self, name: &str) -> Result<Option<String>, Refused> {
        Ok(self.get(name)?.map(String::from))
    }
}

/// `stream` must give up by itself after some time.
pub fn read(mut stream: impl Read, guard: &Guard) -> Result<(Purpose, Request), Refused> {
    let mut bytes = Vec::new();
    let end = match read_head(&mut stream, &mut bytes) {
        Ok(end) => end,
        Err(error) => match error.kind() {
            ErrorKind::UnexpectedEof => return refuse(400, "the request ended before its body"),
            ErrorKind::InvalidData => return refuse(431, "the headers are too large"),
            _ => return refuse(408, "the request took too long"),
        },
    };
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut head = httparse::Request::new(&mut headers);
    if head.parse(&bytes[..end]) != Ok(httparse::Status::Complete(end)) {
        return refuse(400, "this is not an HTTP request, or has too many headers");
    }
    let headers = Headers(head.headers);
    guard.check(&headers)?;
    let mut purposes = [Purpose::Message, Purpose::Presence].into_iter();
    let Some(purpose) = purposes.find(|purpose| head.path == Some(purpose.path())) else {
        return refuse(404, "nothing is at this path");
    };
    if head.method != Some("POST") {
        return refuse(405, "the only method is POST");
    }
    let kind = headers.get("content-type")?.unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    if !kind.eq_ignore_ascii_case("application/json") {
        return refuse(415, "the Content-Type must be application/json");
    }
    let length = headers.get("content-length")?;
    if headers.get("transfer-encoding")?.is_some() || length.is_none() {
        return refuse(411, "the body needs a Content-Length");
    }
    // `parse` alone would take a plus sign.
    let length = length.filter(|n| n.bytes().all(|b| b.is_ascii_digit()));
    let length = match length.map(str::parse::<usize>) {
        Some(Ok(length)) if length <= MAX_BODY => length,
        Some(_) => return refuse(413, "the body is too large"),
        None => return refuse(400, "the Content-Length is not a number"),
    };
    let mut request = Request {
        body: Vec::new(),
        version: headers.owned("mcp-protocol-version")?,
        method: headers.owned("mcp-method")?,
        name: headers.owned("mcp-name")?,
    };
    request.body = match read_body(stream, bytes.split_off(end), length) {
        Ok(body) => body,
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => {
            return refuse(400, "the body is shorter than its Content-Length");
        }
        Err(_) => return refuse(408, "the body took too long"),
    };
    Ok((purpose, request))
}

/// The status and the body of what [`write`] wrote. `stream` must give up by itself after
/// some time.
pub fn read_answer(mut stream: impl Read) -> io::Result<(u16, Vec<u8>)> {
    let invalid = || io::Error::from(ErrorKind::InvalidData);
    let mut bytes = Vec::new();
    let end = read_head(&mut stream, &mut bytes)?;
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut head = httparse::Response::new(&mut headers);
    if head.parse(&bytes[..end]) != Ok(httparse::Status::Complete(end)) {
        return Err(invalid());
    }
    let status = head.code.ok_or_else(invalid)?;
    let length = Headers(head.headers).get("content-length");
    let length = length.ok().flatten().and_then(|text| text.parse().ok());
    let length = length.filter(|length| *length <= MAX_ANSWER);
    let length = length.ok_or_else(invalid)?;
    Ok((status, read_body(stream, bytes.split_off(end), length)?))
}

/// `start` is what came together with the head.
fn read_body(stream: impl Read, start: Vec<u8>, length: usize) -> io::Result<Vec<u8>> {
    let mut body = start;
    body.truncate(length);
    let missing = (length - body.len()) as u64;
    stream.take(missing).read_to_end(&mut body)?;
    match body.len() < length {
        true => Err(ErrorKind::UnexpectedEof.into()),
        false => Ok(body),
    }
}

/// Returns where the head ends. Some of the body can follow it. The error is `UnexpectedEof`
/// if there is no end, and `InvalidData` if it is too large.
fn read_head(stream: &mut impl Read, bytes: &mut Vec<u8>) -> io::Result<usize> {
    const END: &[u8] = b"\r\n\r\n";
    let mut chunk = [0; 4096];
    loop {
        let count = match stream.read(&mut chunk) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(count) => count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        let from = bytes.len().saturating_sub(END.len() - 1);
        bytes.extend(&chunk[..count]);
        let found = bytes[from..].windows(END.len()).position(|w| w == END);
        match found.map(|at| from + at + END.len()) {
            Some(end) if end <= MAX_HEAD => return Ok(end),
            None if bytes.len() <= MAX_HEAD => {}
            _ => return Err(ErrorKind::InvalidData.into()),
        }
    }
}

/// Never sends a header that would let a web page read the answer.
pub fn write(stream: &mut impl Write, status: u16, body: &str) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized\r\nWWW-Authenticate: Bearer",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed\r\nAllow: POST",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Refused",
    };
    let kind = match body {
        "" => "",
        _ => "Content-Type: application/json\r\n",
    };
    let length = body.len();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\n{kind}Content-Length: {length}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}
