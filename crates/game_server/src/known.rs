// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What one player already knows of the world, so that only the rest is sent.
//!
//! A client says which snapshot arrived last. Until it has got one with something new, that
//! comes again with every snapshot that has room for it.

use game_shared::protocol::Other;
use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT};
use physics_api::Motion;
use std::collections::{BTreeMap, VecDeque};
use world::Value;

/// Snapshots to remember until the client says that they arrived. A client remembers at
/// least as many. If its answers take longer, it gets everything each time.
const REMEMBERED: usize = (TICKS_PER_SECOND / TICKS_PER_SNAPSHOT) as usize;

#[derive(Default)]
pub struct Known {
    /// Sent and not confirmed, oldest first.
    sent: VecDeque<Sent>,
    /// The last one that arrived.
    base: Option<Sent>,
    /// How the movers move, by their positions in `Map::movers`.
    pub motions: Told<u16, Motion>,
    /// The properties of entities, by their numbers in `Sharing`.
    pub shared: Told<u64, Value>,
}

/// What was in a snapshot.
#[derive(Default)]
pub struct Sent {
    pub tick: u32,
    pub others: Vec<Other>,
    pub motions: Vec<u16>,
    pub shared: Vec<u64>,
}

impl Known {
    /// The client got the snapshot of this tick. It can say any number.
    pub fn confirm(&mut self, tick: u32) {
        let Some(place) = self.sent.iter().position(|sent| sent.tick == tick) else {
            return;
        };
        let Some(sent) = self.sent.drain(..=place).next_back() else {
            return;
        };
        self.motions.confirm(&sent.motions, tick);
        self.shared.confirm(&sent.shared, tick);
        self.base = Some(sent);
    }

    /// The last snapshot that arrived, if the client still remembers it at this tick.
    pub fn base(&self, tick: u32) -> Option<&Sent> {
        let base = self.base.as_ref()?;
        let age = tick.wrapping_sub(base.tick) / TICKS_PER_SNAPSHOT;
        (age as usize <= REMEMBERED).then_some(base)
    }

    pub fn send(&mut self, sent: Sent) {
        if self.sent.len() == REMEMBERED {
            self.sent.pop_front();
        }
        self.sent.push_back(sent);
    }
}

/// What a client was told about some things. Each value stays until another one arrives.
pub struct Told<K, V>(BTreeMap<K, Last<V>>);

struct Last<V> {
    /// `None` while it only waits for its turn.
    value: Option<V>,
    /// The first tick from which only this value was sent.
    since: u32,
    /// The last tick at which it was sent, or the first at which it was asked about.
    at: u32,
    is_confirmed: bool,
}

impl<K, V> Default for Told<K, V> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<K: Ord + Clone, V: PartialEq> Told<K, V> {
    /// How many ticks ago something was sent last, whatever its value was, or was asked
    /// about first. After a long rest, even a new value counts as old. `None` if the
    /// client knows the value already.
    pub fn waits(&mut self, key: &K, value: &V, tick: u32) -> Option<u32> {
        let Some(last) = self.0.get(key) else {
            let last = Last {
                value: None,
                since: tick,
                at: tick,
                is_confirmed: false,
            };
            self.0.insert(key.clone(), last);
            return Some(0);
        };
        let is_known = last.is_confirmed && last.value.as_ref() == Some(value);
        (!is_known).then(|| tick.wrapping_sub(last.at))
    }

    pub fn tell(&mut self, key: K, value: V, tick: u32) {
        let last = self.0.get(&key);
        let same = last.filter(|last| last.value.as_ref() == Some(&value));
        let last = Last {
            since: same.map_or(tick, |last| last.since),
            is_confirmed: same.is_some_and(|last| last.is_confirmed),
            value: Some(value),
            at: tick,
        };
        self.0.insert(key, last);
    }

    /// They are gone, and their keys never come again.
    pub fn forget(&mut self, keys: &[K]) {
        for key in keys {
            self.0.remove(key);
        }
    }

    /// A snapshot with these arrived. Older ones no longer count for the client.
    fn confirm(&mut self, keys: &[K], tick: u32) {
        for key in keys {
            if let Some(last) = self.0.get_mut(key) {
                last.is_confirmed |= last.since <= tick;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_repeated_until_a_snapshot_with_it_arrived() {
        let mut known = Known::default();
        let [one, two] = [1.0, 2.0].map(|x| Motion::still(glam::Vec3::X * x));
        let send = |known: &mut Known, tick, motion: Option<Motion>| {
            if let Some(motion) = motion {
                known.motions.tell(7, motion, tick);
            }
            known.send(Sent {
                tick,
                motions: motion.map(|_| 7).into_iter().collect(),
                ..Sent::default()
            });
        };
        assert_eq!(known.motions.waits(&7, &one, 2), Some(0));
        send(&mut known, 4, Some(one));
        // This one had no room for it.
        send(&mut known, 6, None);
        assert_eq!(known.motions.waits(&7, &one, 8), Some(4));
        known.confirm(6);
        assert_eq!(known.motions.waits(&7, &one, 8), Some(4));
        // Too late: the client went on with a newer one.
        known.confirm(4);
        assert_eq!(known.motions.waits(&7, &one, 8), Some(4));
        send(&mut known, 8, Some(one));
        known.confirm(8);
        assert_eq!(known.motions.waits(&7, &one, 10), None);

        // It changes and changes back, and nobody knows what arrived.
        send(&mut known, 10, Some(two));
        send(&mut known, 12, Some(one));
        known.confirm(10);
        assert!(known.motions.waits(&7, &one, 14).is_some());
        assert!(known.motions.waits(&7, &two, 14).is_some());
        known.confirm(12);
        assert_eq!(known.motions.waits(&7, &one, 14), None);
    }

    #[test]
    fn changes_begin_with_something_that_the_client_remembers() {
        let mut known = Known::default();
        for tick in (2..=200).step_by(2) {
            known.send(Sent {
                tick,
                ..Sent::default()
            });
        }
        for made_up in [0, 2, 199, 202, u32::MAX] {
            known.confirm(made_up);
            assert!(known.base(202).is_none(), "{made_up}");
        }
        known.confirm(180);
        known.confirm(178);
        assert_eq!(known.base(202).unwrap().tick, 180);
        assert!(known.base(180 + TICKS_PER_SECOND).is_some());
        assert!(known.base(182 + TICKS_PER_SECOND).is_none());
        assert_eq!(known.sent.len(), 10);
    }
}
