// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is in the file of a saved game, in types that exist only for it.
//!
//! The engine translates between these and its own state, so it can change inside while the
//! file stays as it is. `docs/save-structure.md` lists everything, and `AGENTS.md` explains
//! what to do when something has to change. `structure.txt` is what files hold now: a test
//! compares it with these types, so that old files stay readable.
//!
//! The parts of a file are CBOR (RFC 8949), and every value in them has a name. What is
//! equal to its default is left out, and a name that nobody knows is skipped.

mod cbor;
mod info;
mod part;
mod state;
mod structure;

use std::fmt;

pub use cbor::{MAX_DEPTH, MAX_ITEMS, Node, Writer};
pub use info::*;
pub use part::{Apart, Notes, Part};
pub use state::*;
pub use structure::{Described, Field, Form, Structure};

/// The structure that this version writes. It rises with each [`Step`].
pub const FORMAT: u32 = 2;
/// The oldest that it can still read.
pub const OLDEST: u32 = 2;

/// Brings what an older version saved from one format to the next, before it is read. It
/// changes names, kinds and meanings. Nothing is checked yet, so it must leave alone what is
/// not as it expects.
#[derive(Clone, Copy)]
pub struct Step {
    pub info: fn(&mut Node),
    pub state: fn(&mut Node),
}

/// The first one starts at [`OLDEST`].
const STEPS: [Step; (FORMAT - OLDEST) as usize] = [];

/// Why something can't be read or written, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    /// Names and positions, from the outside to the inside.
    place: String,
    why: &'static str,
}

impl Error {
    pub fn new(why: &'static str) -> Self {
        Self {
            place: String::new(),
            why,
        }
    }

    /// The same, seen from one part further outside.
    #[must_use]
    pub fn inside(mut self, name: impl fmt::Display) -> Self {
        self.place = match self.place.is_empty() {
            true => name.to_string(),
            false => format!("{name}.{}", self.place),
        };
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.place.is_empty() {
            true => f.write_str(self.why),
            false => write!(f, "{}: {}", self.place, self.why),
        }
    }
}

impl std::error::Error for Error {}

/// As bytes in the present format. It fails if it is larger than any reader accepts.
pub fn encode(part: &impl Part) -> Result<Vec<u8>, Error> {
    let mut writer = Writer::default();
    part.write(&mut writer);
    writer.finish()
}

/// Reads [`Info`] of this format. The bytes can come from a stranger.
pub fn read_info(bytes: &[u8], format: u32) -> Result<Info, Error> {
    read(bytes, steps(format)?.iter().map(|step| step.info))
}

/// Reads a [`State`] of this format. The bytes can come from a stranger.
pub fn read_state(bytes: &[u8], format: u32) -> Result<State, Error> {
    read(bytes, steps(format)?.iter().map(|step| step.state))
}

fn steps(format: u32) -> Result<&'static [Step], Error> {
    let first = format.checked_sub(OLDEST).filter(|_| format <= FORMAT);
    let first = first.ok_or(Error::new("nobody knows its format"))?;
    Ok(&STEPS[first as usize..])
}

/// Reads a part after these steps. What it has too much is reported in the log.
pub fn read<T: Part>(bytes: &[u8], steps: impl Iterator<Item = fn(&mut Node)>) -> Result<T, Error> {
    let mut node = Node::parse(bytes)?;
    for step in steps {
        step(&mut node);
    }
    let mut notes = Notes::default();
    let part = T::read(node, &mut notes)?;
    notes.report();
    Ok(part)
}

/// Tells whether two things are the same, such as an entity in two versions of a map. It
/// stays the same in every version, because files hold it. This is FNV-1a with 64 bits, and
/// no protection against anybody who wants two things to look alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checksum(u64);

impl Default for Checksum {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Checksum {
    pub fn add(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
        }
    }

    /// With its length, so that one text can't look like two.
    pub fn add_text(&mut self, text: &str) {
        self.add(&(text.len() as u32).to_le_bytes());
        self.add(text.as_bytes());
    }

    /// 0 and -0 are the same.
    pub fn add_number(&mut self, number: f64) {
        self.add(&(number + 0.0).to_bits().to_le_bytes());
    }

    pub fn value(self) -> u64 {
        self.0
    }
}
