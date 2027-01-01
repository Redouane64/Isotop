// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sounds::REPEATED;
use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT};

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
            self.left = Some(REPEATED / TICKS_PER_SNAPSHOT);
        }
        let left = self.left.as_mut()?;
        if tick.is_multiple_of(TICKS_PER_SECOND) {
            *left = (*left).max(1);
        }
        (*left > 0).then(|| self.last.clone())
    }

    pub fn sent(&mut self) {
        self.left = self.left.map(|left| left.saturating_sub(1));
    }
}
