// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::TICKS_PER_SECOND;
use std::collections::VecDeque;

/// What is heard of later than this, in ticks, is no longer news.
const LATE: u32 = TICKS_PER_SECOND / 2;
/// How many to recognise when they come again. A server repeats fewer.
const REMEMBERED: usize = 256;
/// How many can wait until someone takes them.
const WAITING: usize = 32;

/// Finds out which of the server's sounds or effects are new, because each one
/// comes several times, in any order.
pub struct News<T> {
    known: VecDeque<(u32, u8)>,
    waiting: Vec<T>,
}

impl<T> Default for News<T> {
    fn default() -> Self {
        Self {
            known: VecDeque::new(),
            waiting: Vec::new(),
        }
    }
}

impl<T> News<T> {
    /// `now` is the tick of the newest snapshot. `tick` and `number` belong to
    /// nothing else.
    pub fn hear(&mut self, now: u32, tick: u32, number: u8, item: T) {
        let id = (tick, number);
        if tick.saturating_add(LATE) < now || self.known.contains(&id) {
            return;
        }
        if self.known.len() == REMEMBERED {
            self.known.pop_front();
        }
        self.known.push_back(id);
        self.add(item);
    }

    /// Something that this client knew before the server.
    pub fn add(&mut self, item: T) {
        if self.waiting.len() < WAITING {
            self.waiting.push(item);
        }
    }

    pub fn take(&mut self) -> Vec<T> {
        std::mem::take(&mut self.waiting)
    }
}

/// A complete list of the server, of which only the newest counts.
pub struct Newest<T> {
    tick: u32,
    list: Vec<T>,
}

impl<T> Default for Newest<T> {
    fn default() -> Self {
        Self {
            tick: 0,
            list: Vec::new(),
        }
    }
}

impl<T> Newest<T> {
    pub fn hear(&mut self, tick: u32, list: Vec<T>) {
        if tick >= self.tick {
            (self.tick, self.list) = (tick, list);
        }
    }

    pub fn list(&self) -> &[T] {
        &self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_is_news_once_and_not_too_late() {
        let mut news = News::default();
        let mut hear = |now, things: &[(u32, u8)]| {
            for &(tick, number) in things {
                news.hear(now, tick, number, ());
            }
            news.take().len()
        };
        assert_eq!(hear(100, &[(100, 0), (100, 1), (100, 0)]), 2);
        assert_eq!(hear(101, &[(99, 0), (100, 1)]), 1);
        assert_eq!(hear(131, &[(100, 2), (100, 0), (101, 0)]), 1);
    }

    #[test]
    fn a_flood_is_not_kept() {
        let mut news = News::default();
        for tick in 0..2000 {
            news.hear(0, tick, 0, ());
        }
        assert_eq!((news.known.len(), news.take().len()), (REMEMBERED, WAITING));
    }
}
