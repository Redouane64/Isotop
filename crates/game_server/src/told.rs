// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sounds::REPEATED;
use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT};

/// Snapshots that repeat a change.
const TIMES: u32 = REPEATED / TICKS_PER_SNAPSHOT;
/// Ticks between two of them for [`Told::rarer_news`].
const PAUSE: u32 = 10;

/// What one player was told about something that seldom changes, such as the texts on
/// their screen.
#[derive(Default)]
pub struct Told<T> {
    last: T,
    /// How many more times to tell it. `None` while there was never any.
    left: Option<u32>,
}

impl<T: Clone + PartialEq> Told<T> {
    /// The player knows this without being told.
    pub fn knowing(last: T) -> Self {
        Self { last, left: None }
    }

    /// What to tell the player with the snapshot of this tick: everything, several
    /// times after a change and then once in a second, because packets get lost. It comes
    /// again until [`sent`](Self::sent) says that there was room for it.
    pub fn news(&mut self, tick: u32, now: T) -> Option<T> {
        if now != self.last {
            self.last = now;
            self.left = Some(TIMES);
        }
        let left = self.left.as_mut()?;
        if tick.is_multiple_of(TICKS_PER_SECOND) {
            *left = (*left).max(1);
        }
        (*left > 0).then(|| self.last.clone())
    }

    /// Like [`news`](Self::news), for a long list that may change several times in a second:
    /// a change comes at once, but is repeated only now and then.
    pub fn rarer_news(&mut self, tick: u32, now: T) -> Option<T> {
        let news = self.news(tick, now);
        news.filter(|_| self.left == Some(TIMES) || tick.is_multiple_of(PAUSE))
    }

    pub fn sent(&mut self) {
        self.left = self.left.map(|left| left.saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rarer_news_come_at_once_and_then_now_and_then() {
        let mut told = Told::default();
        // There is no room for the first one.
        assert_eq!(told.rarer_news(2, 7), Some(7));
        let mut sent = Vec::new();
        for tick in (4..240).step_by(TICKS_PER_SNAPSHOT as usize) {
            let now = if tick < 24 { 7 } else { 8 };
            if let Some(number) = told.rarer_news(tick, now) {
                told.sent();
                sent.push((tick, number));
            }
        }
        let first = [(4, 7), (10, 7), (20, 7), (24, 8), (30, 8)];
        assert_eq!(sent[..5], first);
        // Nine more, and one in each second.
        assert_eq!(sent[12..], [(110, 8), (120, 8), (180, 8)]);
    }
}
