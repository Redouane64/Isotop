// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reads a stream ahead of what is heard.

use crate::WAITING;
use audio_api::{PlayingId, Stream};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// A stream, and what was read of it but not wanted yet.
pub struct Source {
    pub id: PlayingId,
    stream: Box<dyn Stream>,
    repeat: bool,
    rest: Vec<[i16; 2]>,
    has_ended: bool,
}

/// For the samples that wait to be heard.
pub fn room(rate: u32) -> VecDeque<[i16; 2]> {
    VecDeque::with_capacity((rate * WAITING) as usize)
}

impl Source {
    pub fn new(id: PlayingId, stream: Box<dyn Stream>, repeat: bool) -> Self {
        Self {
            id,
            stream,
            repeat,
            rest: Vec::new(),
            has_ended: false,
        }
    }

    /// Reads until `next` can give this many samples, or the end. Returns whether
    /// nothing will come after those.
    pub fn read(&mut self, wanted: usize) -> bool {
        while self.rest.len() < wanted && !self.has_ended {
            // The file can come from a stranger, and its music is not worth a crash.
            let read = catch_unwind(AssertUnwindSafe(|| {
                let before = self.rest.len();
                self.stream.read(&mut self.rest);
                if self.rest.len() == before && self.repeat {
                    self.stream.rewind();
                    self.stream.read(&mut self.rest);
                }
                self.rest.len() > before
            }));
            self.has_ended = !read.unwrap_or(false);
        }
        self.has_ended && self.rest.len() <= wanted
    }

    pub fn next(&self, wanted: usize) -> &[[i16; 2]] {
        &self.rest[..wanted.min(self.rest.len())]
    }

    pub fn drop_next(&mut self, wanted: usize) {
        self.rest.drain(..wanted.min(self.rest.len()));
    }
}
