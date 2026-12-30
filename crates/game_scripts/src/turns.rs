// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::time::Duration;

/// Steps in a second, and in how many of them entities have to wait before it is
/// worth a line in the log. A computer that pauses the game now and then is no
/// reason for one.
const SECOND: u64 = 60;
const OFTEN: u32 = 15;

/// Decides which entities may run their script. The world asks for each of them
/// once a step, always in the same order. When the time is up, the rest waits,
/// and goes first in the next step. So each gets a turn, however slow others are.
pub struct Turns {
    /// For all entities in a step.
    limit: Duration,
    step: u64,
    spent: Duration,
    /// Entities that asked during this step.
    asked: usize,
    /// How many of them had their turn in the step before.
    skip: usize,
    /// The number of entities before the first one that has to wait.
    waiting: Option<usize>,
    /// Steps of this second in which some had to wait.
    crowded: u32,
    /// Seconds in which that happened often.
    slow_seconds: u64,
}

impl Turns {
    pub fn new(limit: Duration) -> Self {
        Self {
            limit,
            step: 0,
            spent: Duration::ZERO,
            asked: 0,
            skip: 0,
            waiting: None,
            crowded: 0,
            slow_seconds: 0,
        }
    }

    /// Whether the next entity may run now.
    pub fn next(&mut self, step: u64) -> bool {
        if step != self.step {
            *self = Self {
                step,
                skip: self.waiting.unwrap_or(0),
                crowded: match step / SECOND == self.step / SECOND {
                    true => self.crowded,
                    false => 0,
                },
                slow_seconds: self.slow_seconds,
                ..Self::new(self.limit)
            };
        }
        self.asked += 1;
        self.asked > self.skip && self.has_time()
    }

    /// Asked before every call of a script. If not, the entity that asked last
    /// goes first in the next step.
    pub fn has_time(&mut self) -> bool {
        let has_time = self.spent < self.limit;
        if !has_time && self.waiting.is_none() {
            self.waiting = Some(self.asked - 1);
            self.crowded += 1;
            self.slow_seconds += u64::from(self.crowded == OFTEN);
            // Ever more rarely, so that it does not fill the log.
            if self.crowded == OFTEN && self.slow_seconds.is_power_of_two() {
                let seconds = self.slow_seconds;
                tracing::warn!(seconds, "the scripts are too slow, so they run less often");
            }
        }
        has_time
    }

    pub fn spend(&mut self, time: Duration) {
        self.spent += time;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_millis(4);

    /// Which of `count` entities run in this step, if each takes this long.
    fn step(turns: &mut Turns, step: u64, count: usize, time: Duration) -> Vec<usize> {
        let mut ran = Vec::new();
        for entity in 0..count {
            if turns.next(step) {
                turns.spend(time);
                ran.push(entity);
            }
        }
        ran
    }

    #[test]
    fn slow_entities_take_turns() {
        let mut turns = Turns::new(LIMIT);
        let slow = LIMIT / 2;
        assert_eq!(step(&mut turns, 0, 5, slow), [0, 1]);
        assert_eq!(step(&mut turns, 1, 5, slow), [2, 3]);
        assert_eq!(step(&mut turns, 2, 5, slow), [4]);
        assert_eq!(step(&mut turns, 3, 5, slow), [0, 1]);
        // Three were removed, so nobody is left to wait for.
        assert_eq!(step(&mut turns, 4, 2, slow), [0; 0]);
        assert_eq!(step(&mut turns, 5, 2, Duration::ZERO), [0, 1]);
    }

    #[test]
    fn an_entity_without_time_for_all_its_calls_goes_first_next_time() {
        let mut turns = Turns::new(LIMIT);
        assert!(turns.next(0));
        assert!(turns.next(0));
        turns.spend(LIMIT);
        assert!(!turns.has_time());
        assert_eq!(step(&mut turns, 1, 3, Duration::ZERO), [1, 2]);
    }
}
