// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Spreads work over threads.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

/// How much work a map may be, counted in shapes and boxes that lines are
/// compared with. That is about a minute and a half on one core of a computer
/// from 2020.
pub const MAX_WORK: u64 = 10_000_000_000;
pub const TOO_CROWDED: &str = "the map has too many shapes and lights close together to light";
const STOPPED: &str = "the light is no longer needed";

pub struct Workers<'a> {
    pub threads: usize,
    /// Gets the finished share, and returns whether to go on.
    pub on_progress: &'a mut dyn FnMut(f32) -> bool,
    pub done: f32,
    pub work: u64,
}

impl Workers<'_> {
    /// Calls `run` with every number below `count`, and with a counter for the
    /// work. Returns the results in order, whichever thread was first. This is
    /// the given share of everything.
    ///
    /// What it returns depends on nothing but the results: also a map that is too
    /// much work is always refused, because the sum is the same every time.
    pub fn run<T: Send>(
        &mut self,
        share: f32,
        count: usize,
        run: impl Fn(usize, &mut u64) -> T + Sync,
    ) -> Result<Vec<T>, &'static str> {
        let (next, is_stopped) = (AtomicUsize::new(0), AtomicBool::new(false));
        let work = AtomicU64::new(self.work);
        let take_part = |on_progress: &mut dyn FnMut(f32) -> bool| {
            let mut results = Vec::new();
            while !is_stopped.load(Relaxed) {
                let i = next.fetch_add(1, Relaxed);
                if i >= count {
                    break;
                }
                let mut added = 0;
                results.push((i, run(i, &mut added)));
                let is_too_much = work.fetch_add(added, Relaxed) + added > MAX_WORK;
                if is_too_much || !on_progress((i + 1) as f32 / count as f32) {
                    is_stopped.store(true, Relaxed);
                }
            }
            results
        };
        let done = self.done;
        let mut all = std::thread::scope(|scope| {
            let others: Vec<_> = (1..self.threads.min(count))
                .map(|_| scope.spawn(|| take_part(&mut |_| true)))
                .collect();
            let mut all = take_part(&mut |part| (self.on_progress)(done + part * share));
            for other in others {
                all.extend(other.join().expect("a thread for light failed"));
            }
            all
        });
        self.done += share;
        self.work = work.into_inner();
        if self.work > MAX_WORK {
            return Err(TOO_CROWDED);
        }
        if all.len() < count {
            return Err(STOPPED);
        }
        all.sort_unstable_by_key(|(i, _)| *i);
        Ok(all.into_iter().map(|(_, result)| result).collect())
    }
}
