// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sounds::REPEATED;
use game_shared::TICKS_PER_SECOND;

/// What one player was told about something that seldom changes, such as the texts on
/// their screen.
#[derive(Default)]
pub struct Told<T> {
    last: T,
    /// When that was new. `None` while there was never any.
    changed: Option<u32>,
}

impl<T: Clone + PartialEq> Told<T> {
    /// What to tell the player with the snapshot of this tick: everything, several
    /// times after a change and then once in a second, because packets get lost.
    pub fn news(&mut self, tick: u32, now: T) -> Option<T> {
        if now != self.last {
            self.last = now;
            self.changed = Some(tick);
        }
        let is_new = tick.wrapping_sub(self.changed?) < REPEATED;
        (is_new || tick.is_multiple_of(TICKS_PER_SECOND)).then(|| self.last.clone())
    }
}
