// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Calls a [`Server`](crate::Server) from another process, for the helper of an agent.

use std::io;

use serde_json::Value;

use crate::http::Request;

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
    TooLong,
    Cancelled,
}

/// A request that waits for its answer.
pub struct Sent {}

/// Lets another thread withdraw a request.
#[derive(Clone)]
pub struct Canceller {}

pub fn send(_address: &Address, _request: &Request) -> Result<Sent, CallError> {
    todo!("#288")
}

impl Sent {
    pub fn canceller(&self) -> Canceller {
        todo!("#288")
    }

    /// The message of the server, which can be an error of the protocol.
    pub fn answer(self) -> Result<Value, CallError> {
        todo!("#288")
    }
}

impl Canceller {
    /// The server then notices that nobody waits any more.
    pub fn cancel(&self) {
        todo!("#288")
    }
}

/// Says that an agent with this name is there, until it is dropped.
pub struct Attendance {}

pub fn attend(_address: &Address, _name: &str) -> io::Result<Attendance> {
    todo!("#288")
}

impl Attendance {
    /// Whether the server is gone.
    pub fn is_over(&self) -> bool {
        todo!("#288")
    }
}
