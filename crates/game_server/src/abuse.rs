// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reports packets that had no effect.

use std::time::Duration;

/// A wave of abuse has ended when this long passes without any.
const WAVE_PAUSE: Duration = Duration::from_secs(5);
/// A wave that goes on is reported this often.
const WAVE_LENGTH: Duration = Duration::from_secs(600);
/// Fewer dropped packets than this also happen without any abuse.
const WAVE_SIZE: u64 = 100;

/// Why a packet had no effect.
#[derive(Clone, Copy, Debug)]
pub enum Dropped {
    /// Not a packet of this protocol.
    Malformed,
    /// No real client sends this.
    Impossible,
    /// The token or session is wrong or too old.
    Unknown,
    /// Over a limit.
    Excessive,
    /// An answer that the system refused to send.
    Unsent,
}

/// Counts dropped packets, to report many of them as one event. It says nothing
/// about who sent them: that is personal data, and often forged.
#[derive(Default)]
pub struct Wave {
    /// When it started and when the last packet was dropped.
    times: Option<(Duration, Duration)>,
    counts: [u64; 5],
}

impl Wave {
    pub fn count(&mut self, reason: Dropped, now: Duration) {
        self.counts[reason as usize] += 1;
        self.times = Some((self.times.map_or(now, |(start, _)| start), now));
    }

    pub fn report_if_over(&mut self, now: Duration) {
        let over = self.times.is_some_and(|(start, last)| {
            now.saturating_sub(last) >= WAVE_PAUSE || now.saturating_sub(start) >= WAVE_LENGTH
        });
        if over {
            self.report();
        }
    }

    pub fn report(&mut self) {
        let Self { times, counts } = std::mem::take(self);
        let Some((start, last)) = times else { return };
        let seconds = last.saturating_sub(start).as_secs();
        let [malformed, impossible, unknown, excessive, unsent] = counts;
        macro_rules! event {
            ($level:ident) => {
                tracing::$level!(
                    seconds,
                    malformed,
                    impossible,
                    unknown,
                    excessive,
                    unsent,
                    "dropped packets"
                )
            };
        }
        match counts.iter().sum::<u64>() >= WAVE_SIZE {
            true => event!(warn),
            false => event!(debug),
        }
    }
}
