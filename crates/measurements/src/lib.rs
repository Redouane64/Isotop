// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the time and the memory of a program go. `docs/performance-view.md` describes it.
//!
//! Any module measures itself, and what it measures shows up in the view and in reports by
//! itself:
//!
//! ```
//! fn think(monsters: &[&str]) {
//!     // Until the end of the function. What others measure meanwhile counts for them.
//!     let _time = measurements::time("monsters");
//!     measurements::add("Monsters that think", monsters.len() as u64);
//! }
//!
//! let mut recorder = measurements::Recorder::default();
//! recorder.begin("game");
//! think(&["zombie", "crab"]);
//! recorder.pause();
//! let report = recorder.report().unwrap();
//! assert!(report.times.iter().any(|time| time.name == "monsters"));
//! assert!(report.counts.iter().any(|count| count.last == 2));
//! ```
//!
//! Only a program with a [`Recorder`] between [`begin`](Recorder::begin) and
//! [`end`](Recorder::end) looks at the clock. Otherwise, all this costs next to nothing.
//! It holds for one thread: what runs beside the frames doesn't make them slower.

mod memory;
mod recorder;
mod report;

pub use recorder::{Frame, MAX_FRAMES, Recorder};
pub use report::{CountReport, Report, SlowFrame, Spread, TimeReport};

use schemars::JsonSchema;
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::time::{Duration, Instant};

/// Between two frames, or until the screen takes the next picture.
pub const WAITING: &str = "waiting";
/// All that the program has in the memory of the computer.
pub const MEMORY: &str = "Memory";
/// What renderers report.
pub const DRAW_CALLS: &str = "Draw calls";
pub const TRIANGLES: &str = "Triangles";
pub const TEXTURE_MEMORY: &str = "Textures";
pub const MESH_MEMORY: &str = "Meshes";
pub const ENTITIES: &str = "Entities";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Unit {
    Number,
    Bytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    pub name: &'static str,
    pub unit: Unit,
    pub value: u64,
}

struct Open {
    name: &'static str,
    began: Instant,
    /// What others measured meanwhile.
    inner: Duration,
}

#[derive(Default)]
struct Present {
    /// Tells timings apart that began in an earlier frame.
    frame: u64,
    open: Vec<Open>,
    times: Vec<(&'static str, Duration)>,
    counts: Vec<Count>,
    calls: u64,
}

impl Present {
    fn close(&mut self) {
        let Some(open) = self.open.pop() else {
            return;
        };
        let took = open.began.elapsed();
        if let Some(outer) = self.open.last_mut() {
            outer.inner += took;
        }
        add_time(&mut self.times, open.name, took.saturating_sub(open.inner));
    }
}

fn add_time(times: &mut Vec<(&'static str, Duration)>, name: &'static str, time: Duration) {
    match times.iter_mut().find(|(known, _)| *known == name) {
        Some((_, sum)) => *sum += time,
        None => times.push((name, time)),
    }
}

thread_local! {
    static IS_ON: Cell<bool> = const { Cell::new(false) };
    static MODULE: Cell<Option<&'static str>> = const { Cell::new(None) };
    static PRESENT: RefCell<Present> = RefCell::new(Present::default());
}

/// Whether a frame is being measured on this thread, for what is only worth counting then.
pub fn is_on() -> bool {
    IS_ON.get()
}

/// Measures until it is dropped.
#[must_use = "it measures until it is dropped"]
pub struct Timing {
    /// The frame and how many were open before. `None` if nothing is measured.
    place: Option<(u64, usize)>,
    /// It belongs to its thread.
    _thread: PhantomData<*const ()>,
}

/// Counts the time until the end of the scope for a module, whose name it should be. What
/// others measure meanwhile counts for them instead.
pub fn time(name: &'static str) -> Timing {
    let place = is_on().then(|| {
        PRESENT.with_borrow_mut(|present| {
            present.calls += 1;
            present.open.push(Open {
                name,
                began: Instant::now(),
                inner: Duration::ZERO,
            });
            (present.frame, present.open.len() - 1)
        })
    });
    Timing {
        place,
        _thread: PhantomData,
    }
}

impl Drop for Timing {
    fn drop(&mut self) {
        let Some((frame, depth)) = self.place else {
            return;
        };
        PRESENT.with_borrow_mut(|present| {
            // Another frame may have begun, after an error in this one.
            while present.frame == frame && present.open.len() > depth {
                present.close();
            }
        });
    }
}

/// Adds to a number of this frame, such as the draw calls.
pub fn add(name: &'static str, more: u64) {
    count(name, Unit::Number, |value| value.saturating_add(more));
}

/// Says how many there are, such as entities.
pub fn set(name: &'static str, value: u64) {
    count(name, Unit::Number, |_| value);
}

/// Says how much memory something takes.
pub fn set_bytes(name: &'static str, value: u64) {
    count(name, Unit::Bytes, |_| value);
}

fn count(name: &'static str, unit: Unit, change: impl FnOnce(u64) -> u64) {
    if !is_on() {
        return;
    }
    PRESENT.with_borrow_mut(|Present { counts, calls, .. }| {
        *calls += 1;
        match counts.iter_mut().find(|count| count.name == name) {
            Some(count) => count.value = change(count.value),
            None => counts.push(Count {
                name,
                unit,
                value: change(0),
            }),
        }
    });
}

/// The module that registers itself at the moment. Whoever keeps something from modules to
/// run it later, such as the logic of entities, measures it under this name. So a module
/// shows up even if it measures nothing.
pub fn module() -> Option<&'static str> {
    MODULE.get()
}

/// For the program that registers the modules. Returns what `register` does.
pub fn registering<T>(module: &'static str, register: impl FnOnce() -> T) -> T {
    struct Restore(Option<&'static str>);
    impl Drop for Restore {
        fn drop(&mut self) {
            MODULE.set(self.0);
        }
    }
    let _restore = Restore(MODULE.replace(Some(module)));
    register()
}
