// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How long packets take to a player and back. The client says which snapshot arrived last,
//! so it can say anything: this is only good for showing it.

use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT};
use std::collections::VecDeque;
use std::time::Duration;

/// Snapshots whose time is remembered: those of 4 seconds, which is the longest that can be
/// measured.
const REMEMBERED: usize = (4 * TICKS_PER_SECOND / TICKS_PER_SNAPSHOT) as usize;
/// How much a new measurement counts, so that the number can be read.
const WEIGHT: f32 = 0.1;

#[derive(Default)]
pub struct Delay {
    /// The ticks of snapshots that were not confirmed, and when they were sent.
    sent: VecDeque<(u32, Duration)>,
    /// In seconds.
    smooth: Option<f32>,
}

impl Delay {
    pub fn sent(&mut self, tick: u32, now: Duration) {
        if self.sent.len() == REMEMBERED {
            self.sent.pop_front();
        }
        self.sent.push_back((tick, now));
    }

    /// Only the first packet that names a snapshot counts, because the client repeats it.
    pub fn confirm(&mut self, tick: u32, now: Duration) {
        let Some(place) = self.sent.iter().position(|(sent, _)| *sent == tick) else {
            return;
        };
        let Some((_, at)) = self.sent.drain(..=place).next_back() else {
            return;
        };
        let new = now.saturating_sub(at).as_secs_f32();
        let smooth = self.smooth.map_or(new, |old| old + (new - old) * WEIGHT);
        self.smooth = Some(smooth);
    }

    /// `None` until the first answer.
    pub fn get(&self) -> Option<Duration> {
        self.smooth.map(Duration::from_secs_f32)
    }

    pub fn seconds(&self) -> f32 {
        self.smooth.unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_the_time_until_the_answer() {
        let at = |tick: u32| Duration::from_millis(u64::from(tick) * 10);
        let mut delay = Delay::default();
        delay.confirm(5, at(5));
        assert_eq!(delay.get(), None);
        for tick in 1..400 {
            delay.sent(tick, at(tick));
            if tick > 8 {
                delay.confirm(tick - 8, at(tick));
                // Repeated ones and old ones don't count.
                delay.confirm(tick - 8, at(tick + 90));
                delay.confirm(1, at(tick + 90));
            }
        }
        assert!((delay.seconds() - 0.08).abs() < 0.001);
        for tick in 400..1000 {
            delay.sent(tick, at(tick));
        }
        assert_eq!(delay.sent.len(), REMEMBERED);
    }
}
