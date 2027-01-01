// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The restricted process, as the game sees it.

use crate::message::{Answer, Ask, Outgoing, look_for_message, next_message};
use crate::{ARGUMENT, system};
use std::fs::File;
use std::io::{self, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How much longer than its scripts the process may take to answer, for all calls
/// together. The language inside ends scripts itself, so this is only for a very busy
/// computer, or for a process that somebody else controls. Without a limit for all
/// together, that one could slow down every picture.
const GRACE: Duration = Duration::from_millis(250);
/// One part of the time that passes comes back.
const GRACE_COMES_BACK: u32 = 50;
/// How often the process is looked at.
const LOOK: Duration = Duration::from_millis(20);
/// To start and restrict itself. Antivirus programs can take long to look at a program.
const START_TIME: Duration = Duration::from_secs(30);
/// How much longer the process may calculate than the game waits for it. It has nothing to
/// do between the calls.
const MOST_ALONE: Duration = Duration::from_millis(500);
/// One part of the time that passes is forgiven, because systems don't count exactly.
const FORGIVEN: u32 = 10;

pub struct Process {
    to: File,
    from: BufReader<File>,
    outgoing: Outgoing,
    message: Vec<u8>,
    watched: Arc<Watched>,
}

/// What its guard looks at, in a thread of its own. Reading from the process can't wait
/// for only some time on every system, but it ends together with the process.
struct Watched {
    child: Mutex<system::Child>,
    waiting: Mutex<Waiting>,
    /// Whether it was ended because it took too long.
    is_late: AtomicBool,
    has_ended: AtomicBool,
}

/// How long the game waits for the process.
struct Waiting {
    /// Since when it waits now, and how long it does so at most.
    now: Option<(Instant, Duration)>,
    /// All times before.
    earlier: Duration,
    grace: Duration,
    rested: Instant,
}

impl Waiting {
    fn is_over(&self) -> bool {
        self.now
            .is_some_and(|(start, time)| start.elapsed() >= time + self.grace)
    }

    fn all(&self) -> Duration {
        self.earlier
            + self
                .now
                .map_or(Duration::ZERO, |(start, _)| start.elapsed())
    }
}

impl Process {
    /// Waits until the process has restricted itself.
    pub fn start() -> Result<Self, String> {
        let failed = |error: io::Error| format!("their process can't start: {error}");
        let (sender, receiver) = channel();
        let guard = thread::Builder::new().name("script process".into());
        // The process may end with the thread that started it, so that is the guard.
        let guarding = guard.spawn(move || {
            let started = start();
            let watched = started.as_ref().ok().map(|(watched, ..)| watched.clone());
            if sender.send(started).is_ok()
                && let Some(watched) = watched
            {
                watched.guard();
            }
        });
        guarding.map_err(failed)?;
        let started = receiver.recv().map_err(io::Error::other);
        let (watched, to, from) = started.flatten().map_err(failed)?;
        let mut process = Self {
            to,
            from: BufReader::with_capacity(1 << 16, from),
            outgoing: Outgoing::default(),
            message: Vec::new(),
            watched,
        };
        let answer = process.next().map_err(failed)?;
        process.rest();
        // Only scripts use it up.
        lock(&process.watched.waiting).grace = GRACE;
        match answer {
            Answer::Ready => Ok(process),
            Answer::Unrestricted(why) => Err(format!("their process can't be restricted: {why}")),
            _ => Err(failed(io::ErrorKind::InvalidData.into())),
        }
    }

    /// The process has to be done after `time` and what is left of its grace.
    pub fn work(&mut self, time: Duration) {
        let mut waiting = lock(&self.watched.waiting);
        let back = waiting.rested.elapsed() / GRACE_COMES_BACK;
        waiting.grace = (waiting.grace + back).min(GRACE);
        waiting.now = Some((Instant::now(), time));
    }

    /// Nothing is expected from it until the next [`Self::work`].
    pub fn rest(&mut self) {
        let mut waiting = lock(&self.watched.waiting);
        if let Some((start, time)) = waiting.now.take() {
            let took = start.elapsed();
            waiting.earlier += took;
            waiting.grace = waiting.grace.saturating_sub(took.saturating_sub(time));
            waiting.rested = Instant::now();
        }
    }

    /// Goes out with the next message.
    pub fn add(&mut self, ask: &Ask) {
        self.outgoing.add(&ask.encode());
    }

    pub fn ask(&mut self, ask: &Ask) -> io::Result<Answer> {
        self.add(ask);
        self.outgoing.send(&mut self.to)?;
        look_for_message(&self.from);
        self.next()
    }

    fn next(&mut self) -> io::Result<Answer> {
        next_message(&mut self.from, &mut self.message)?;
        Answer::decode(&self.message).ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    /// Whether it was ended because it took too long.
    pub fn is_late(&self) -> bool {
        self.watched.is_late.load(Ordering::Acquire)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.watched.has_ended.store(true, Ordering::Release);
        lock(&self.watched.child).end();
    }
}

fn start() -> io::Result<(Arc<Watched>, File, File)> {
    let (child, to, from) = system::Child::start(&system::this_program()?, ARGUMENT)?;
    let now = Instant::now();
    let watched = Watched {
        child: Mutex::new(child),
        waiting: Mutex::new(Waiting {
            now: Some((now, START_TIME)),
            earlier: Duration::ZERO,
            grace: GRACE,
            rested: now,
        }),
        is_late: AtomicBool::new(false),
        has_ended: AtomicBool::new(false),
    };
    Ok((Arc::new(watched), to, from))
}

impl Watched {
    fn guard(&self) {
        // At the last look, and how long it has calculated alone until then.
        let (mut looked, mut before) = (Instant::now(), None);
        let mut alone = Duration::ZERO;
        while !self.has_ended.load(Ordering::Acquire) {
            let mut child = lock(&self.child);
            let worked = child.worked().unwrap_or_default();
            let (waited, is_late) = {
                let waiting = lock(&self.waiting);
                (waiting.all(), waiting.is_over())
            };
            if let Some((worked_before, waited_before)) = before.replace((worked, waited)) {
                let forgiven = looked.elapsed() / FORGIVEN + (waited - waited_before);
                alone = (alone + worked.saturating_sub(worked_before)).saturating_sub(forgiven);
            }
            looked = Instant::now();
            if is_late || child.is_too_large() || alone > MOST_ALONE {
                self.is_late.store(is_late, Ordering::Release);
                child.end();
                return;
            }
            drop(child);
            thread::sleep(LOOK);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
