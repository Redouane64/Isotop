// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::sounds::REPEATED;
use game_shared::TICKS_PER_SECOND;
use world::{ScreenPlace, ScreenText};

type Written = Vec<(ScreenPlace, ScreenText)>;

/// What one player was told about the texts on their screen.
#[derive(Default)]
pub struct Texts {
    last: Written,
    /// When that was new. `None` while there was never any.
    changed: Option<u32>,
}

impl Texts {
    /// What to tell the player with the snapshot of this tick: everything, several
    /// times after a change and then once in a second, because packets get lost.
    pub fn news(&mut self, tick: u32, now: Written) -> Option<Written> {
        if now != self.last {
            self.last = now;
            self.changed = Some(tick);
        }
        let is_new = tick.wrapping_sub(self.changed?) < REPEATED;
        (is_new || tick.is_multiple_of(TICKS_PER_SECOND)).then(|| self.last.clone())
    }
}
