// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a crashed program still tells the process that watches it. Anything can be broken
//! here, even the memory of this program, and any lock can be held for ever. So nothing
//! here allocates, the most important parts go out first, and the other process ends this
//! one if it hangs.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

pub use system::{Process, detach, into_file, own_start};

use std::collections::{BTreeMap, VecDeque};
use std::fmt::{self, Write as _};
use std::fs::File;
use std::io::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::Duration;

/// Each is sent as its letter, the number of its bytes and the bytes.
#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Part {
    What = b'w',
    Fact = b'f',
    /// Where in this program, as 8 bytes.
    OwnCall = b'o',
    OtherCall = b'c',
    Message = b'm',
    End = b'e',
}

/// Calls of functions. More don't help, and a full stack has very many.
const MAX_CALLS: usize = 100;

static TELLER: OnceLock<Teller> = OnceLock::new();
/// The thread that tells about its crash, or 0.
static TELLING: AtomicUsize = AtomicUsize::new(0);

struct Teller {
    to: File,
    facts: Arc<Mutex<BTreeMap<String, String>>>,
    history: Arc<Mutex<VecDeque<String>>>,
}

/// From now on, every crash is told to the process that reads from `to`.
pub fn tell(
    to: File,
    facts: Arc<Mutex<BTreeMap<String, String>>>,
    history: Arc<Mutex<VecDeque<String>>>,
) {
    let teller = Teller { to, facts, history };
    if TELLER.set(teller).is_ok() {
        system::install();
    }
}

/// Runs in the thread that crashed. `thread` is never 0. Returns if the program should end
/// now.
fn crashed(thread: usize, what: &Text, calls: impl FnOnce(&mut Calls)) {
    let Some(teller) = TELLER.get() else {
        return;
    };
    match TELLING.compare_exchange(0, thread, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {}
        // Telling has crashed too.
        Err(telling) if telling == thread => return,
        // The other thread ends the program soon.
        Err(_) => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
    }
    teller.send(Part::What, what.bytes());
    let mut name = Text::default();
    name.add(b"thread: ");
    system::thread_name(&mut name);
    teller.send(Part::Fact, name.bytes());
    calls(&mut Calls { teller, number: 0 });
    if let Some(facts) = lock_soon(&teller.facts) {
        for (name, value) in facts.iter() {
            teller.send_text(Part::Fact, format_args!("{name}: {value}"));
        }
    }
    if let Some(history) = lock_soon(&teller.history) {
        for line in history.iter() {
            teller.send(Part::Message, line.as_bytes());
        }
    }
    teller.send(Part::End, &[]);
}

/// The crashed thread itself may hold it.
fn lock_soon<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    for _ in 0..20 {
        match mutex.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(guard)) => return Some(guard.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    None
}

impl Teller {
    fn send(&self, part: Part, bytes: &[u8]) {
        let mut to = &self.to;
        let [a, b, c, d] = (bytes.len() as u32).to_le_bytes();
        // Without the other process, nobody is left to tell.
        let _ = to.write_all(&[part as u8, a, b, c, d]);
        let _ = to.write_all(bytes);
    }

    fn send_text(&self, part: Part, text: fmt::Arguments) {
        let mut short = Text::default();
        let _ = short.write_fmt(text);
        self.send(part, short.bytes());
    }
}

/// The calls that led to the crash, from the last one.
struct Calls<'a> {
    teller: &'a Teller,
    number: usize,
}

impl Calls<'_> {
    /// `address` is where the crash was, or where a call returns to. Returns whether there
    /// is room for more.
    fn add(&mut self, address: usize) -> bool {
        // The call itself is before the place where it returns to.
        let address = address.saturating_sub(usize::from(self.number > 0));
        self.number += 1;
        let mut text = Text::default();
        match system::module(address, &mut text) {
            Some(start) if start == own_start() => {
                let place = (address - start) as u64;
                self.teller.send(Part::OwnCall, &place.to_le_bytes());
            }
            Some(_) => self.teller.send(Part::OtherCall, text.bytes()),
            None => {
                let text = format_args!("{address:#x}, which is in no file");
                self.teller.send_text(Part::OtherCall, text);
            }
        }
        self.number < MAX_CALLS
    }
}

/// A short text. What doesn't fit is missing.
struct Text {
    bytes: [u8; 400],
    length: usize,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            bytes: [0; 400],
            length: 0,
        }
    }
}

impl Text {
    fn add(&mut self, bytes: &[u8]) {
        for (to, from) in self.bytes[self.length..].iter_mut().zip(bytes) {
            *to = *from;
            self.length += 1;
        }
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl fmt::Write for Text {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.add(text.as_bytes());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_end() {
        let mut text = Text::default();
        text.add(b"ab");
        text.add(&[b'c'; 1000]);
        assert_eq!(text.bytes().len(), 400);
        assert!(text.bytes().starts_with(b"abc"));
    }
}
