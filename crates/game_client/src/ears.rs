// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::Played;
use std::collections::VecDeque;
use world::Sound;

/// A sound that is heard of later than this, in ticks, is no longer news.
const LATE: u32 = TICKS_PER_SECOND / 2;
/// Sounds to recognise when they come again. A server repeats fewer.
const REMEMBERED: usize = 256;
/// Sounds that can wait to be played.
const WAITING: usize = 32;

/// Finds out which of the server's sounds are new, because each one comes several
/// times, in any order.
#[derive(Default)]
pub struct Ears {
    heard: VecDeque<(u32, u8)>,
    waiting: Vec<Sound>,
}

impl Ears {
    /// `tick` is that of the newest snapshot.
    pub fn hear(&mut self, tick: u32, sounds: Vec<Played>) {
        for played in sounds {
            let id = (played.tick, played.number);
            if played.tick.saturating_add(LATE) < tick || self.heard.contains(&id) {
                continue;
            }
            if self.heard.len() == REMEMBERED {
                self.heard.pop_front();
            }
            self.heard.push_back(id);
            if self.waiting.len() < WAITING {
                self.waiting.push(played.sound);
            }
        }
    }

    pub fn take(&mut self) -> Vec<Sound> {
        std::mem::take(&mut self.waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn played(tick: u32, number: u8) -> Played {
        let sound = Sound::new("bell", Vec3::ZERO, 5.0).unwrap();
        Played {
            tick,
            number,
            sound,
        }
    }

    #[test]
    fn a_sound_is_heard_once_and_not_too_late() {
        let mut ears = Ears::default();
        ears.hear(100, vec![played(100, 0), played(100, 1), played(100, 0)]);
        ears.hear(101, vec![played(99, 0), played(100, 1)]);
        assert_eq!(ears.take().len(), 3);
        ears.hear(131, vec![played(100, 2), played(100, 0), played(101, 0)]);
        assert_eq!(ears.take().len(), 1);
    }

    #[test]
    fn a_flood_of_sounds_is_not_kept() {
        let mut ears = Ears::default();
        for tick in 0..2000 {
            ears.hear(0, vec![played(tick, 0)]);
        }
        assert_eq!((ears.heard.len(), ears.take().len()), (REMEMBERED, WAITING));
    }
}
