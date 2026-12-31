// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Count, IS_ON, MEMORY, PRESENT, Unit, WAITING, add_time, memory, time};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How many frames a recorder remembers: a minute with 60 in a second.
pub const MAX_FRAMES: usize = 3600;
/// Asking the system takes longer than all else here.
const MEMORY_EVERY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// Since the first frame.
    pub at: Duration,
    /// From its start to the start of the next one.
    pub took: Duration,
    /// Together as long as the whole frame. In the order in which they ended first.
    pub times: Vec<(&'static str, Duration)>,
    pub counts: Vec<Count>,
    /// How often something was timed or counted, which tells what measuring costs.
    pub calls: u64,
}

/// Measures the frames of a program, and remembers the last [`MAX_FRAMES`].
#[derive(Default)]
pub struct Recorder {
    frames: VecDeque<Frame>,
    first: Option<Instant>,
    /// When the last frame began, which lasts until the next one does.
    last: Option<(Instant, Option<Frame>)>,
    memory: Option<(Instant, u64)>,
}

impl Recorder {
    /// Starts a frame, and ends the last one. What nobody measures counts for `name`.
    pub fn begin(&mut self, name: &'static str) {
        let now = Instant::now();
        self.finish(now);
        self.last = Some((now, None));
        IS_ON.set(true);
        PRESENT.with_borrow_mut(|present| {
            present.frame += 1;
            present.open.clear();
            present.times.clear();
            present.counts.clear();
            present.calls = 0;
        });
        // `end` closes it.
        std::mem::forget(time(name));
    }

    /// Stops measuring until the next frame. The time until then counts as [`WAITING`].
    pub fn end(&mut self) {
        let Some((began, frame @ None)) = &mut self.last else {
            return;
        };
        let began = *began;
        let first = *self.first.get_or_insert(began);
        let (times, mut counts, calls) = PRESENT.with_borrow_mut(|present| {
            while !present.open.is_empty() {
                present.close();
            }
            (
                std::mem::take(&mut present.times),
                std::mem::take(&mut present.counts),
                present.calls,
            )
        });
        IS_ON.set(false);
        let is_old = |(at, _): &(Instant, u64)| at.elapsed() >= MEMORY_EVERY;
        if self.memory.as_ref().is_none_or(is_old) {
            self.memory = memory::used().map(|bytes| (Instant::now(), bytes));
        }
        if let Some((_, value)) = self.memory {
            counts.push(Count {
                name: MEMORY,
                unit: Unit::Bytes,
                value,
            });
        }
        *frame = Some(Frame {
            at: began - first,
            took: Duration::ZERO,
            times,
            counts,
            calls,
        });
    }

    /// Ends the last frame too. Call it when no more frames follow for now, or the time until
    /// the next one counts for the last.
    pub fn pause(&mut self) {
        self.end();
        self.finish(Instant::now());
    }

    fn finish(&mut self, now: Instant) {
        let Some((began, Some(mut frame))) = self.last.take() else {
            return;
        };
        frame.took = now - began;
        let measured = frame.times.iter().map(|(_, time)| *time).sum();
        let rest = frame.took.saturating_sub(measured);
        add_time(&mut frame.times, WAITING, rest);
        if self.frames.len() == MAX_FRAMES {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }

    /// Those that have ended, the oldest first.
    pub fn frames(&self) -> &VecDeque<Frame> {
        &self.frames
    }

    /// Forgets all frames.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some((_, None)) = self.last {
            IS_ON.set(false);
        }
    }
}
