// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Messages over standard input and output: each is one line of JSON.

use std::io::{self, BufRead};

use crate::http::Request;

#[derive(Debug, PartialEq)]
pub enum Line {
    Message(Vec<u8>),
    /// Longer than `http::MAX_BODY`. All of it was skipped.
    TooLong,
}

/// `None` at the end of the input.
pub fn read(_input: &mut impl BufRead) -> io::Result<Option<Line>> {
    todo!("#288")
}

/// Gives a message what clients send over HTTP as headers. `agreed` is the version from the
/// handshake, if there was one.
pub fn to_request(_message: Vec<u8>, _agreed: Option<&str>) -> Request {
    todo!("#288")
}
