// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Who is not heard. There are no accounts, so a mute holds for an address: whoever leaves
//! and comes back, or joins a second time, stays muted.

use net_api::limit::owner;
use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, SocketAddr};

/// Mutes in one list. After that, the oldest ends.
const MAX_MUTES: usize = 256;

/// A player, or one who has left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Someone {
    /// The one that people see. It stays the same when the map changes.
    pub number: u32,
    pub address: SocketAddr,
}

/// One address, without those who were already there when it was muted, such as others
/// behind the same router.
struct Mute {
    owner: IpAddr,
    spared: Vec<u32>,
    /// The same for those who have not come back since the map changed, and could do so as
    /// someone new.
    expected: Vec<SocketAddr>,
}

impl Mute {
    fn covers(&self, someone: Someone) -> bool {
        self.owner == owner(someone.address.ip()) && !self.spared.contains(&someone.number)
    }
}

#[derive(Default)]
struct List(VecDeque<Mute>);

impl List {
    fn covers(&self, someone: Someone) -> bool {
        self.0.iter().any(|mute| mute.covers(someone))
    }

    fn set(&mut self, someone: Someone, is_muted: bool, present: &[Someone]) {
        if !is_muted {
            self.0.retain(|mute| !mute.covers(someone));
        } else if !self.covers(someone) {
            if self.0.len() == MAX_MUTES {
                self.0.pop_front();
            }
            // Of any address, because only those of this one matter.
            let others = present
                .iter()
                .filter(|other| other.number != someone.number);
            self.0.push_back(Mute {
                owner: owner(someone.address.ip()),
                spared: others.map(|other| other.number).collect(),
                expected: Vec::new(),
            });
        }
    }

    fn joined(&mut self, someone: Someone) {
        for mute in &mut self.0 {
            let place = mute.expected.iter().position(|a| *a == someone.address);
            if let Some(place) = place {
                mute.expected.swap_remove(place);
                if !mute.spared.contains(&someone.number) {
                    mute.spared.push(someone.number);
                }
            }
        }
    }

    fn map_changes(&mut self, present: &[Someone], is_expected: impl Fn(SocketAddr) -> bool) {
        for mute in &mut self.0 {
            let spared = present.iter().filter(|p| mute.spared.contains(&p.number));
            let spared: Vec<Someone> = spared.copied().collect();
            let is_spared = |address| spared.iter().any(|p| p.address == address);
            mute.expected.retain(|a| is_expected(*a) && !is_spared(*a));
            mute.expected.extend(spared.iter().map(|p| p.address));
            // Whoever goes on as the same player can take longer than the others.
            mute.spared = spared.iter().map(|p| p.number).collect();
        }
    }
}

#[derive(Default)]
pub struct Mutes {
    /// By whoever runs the server.
    by_server: List,
    /// By players for themselves, until they leave. Their addresses stay the same when the
    /// map changes.
    own: BTreeMap<SocketAddr, List>,
}

impl Mutes {
    /// Whether nobody hears them.
    pub fn is_muted(&self, someone: Someone) -> bool {
        self.by_server.covers(someone)
    }

    /// Whether the player with the address `by` doesn't want to hear them.
    pub fn is_muted_by(&self, by: SocketAddr, someone: Someone) -> bool {
        self.own.get(&by).is_some_and(|list| list.covers(someone))
    }

    /// `present` is everyone who plays.
    pub fn set(&mut self, someone: Someone, is_muted: bool, present: &[Someone]) {
        self.by_server.set(someone, is_muted, present);
    }

    pub fn set_by(
        &mut self,
        by: SocketAddr,
        someone: Someone,
        is_muted: bool,
        present: &[Someone],
    ) {
        let list = self.own.entry(by).or_default();
        list.set(someone, is_muted, present);
        if list.0.is_empty() {
            self.own.remove(&by);
        }
    }

    pub fn joined(&mut self, someone: Someone) {
        let lists = self.own.values_mut().chain([&mut self.by_server]);
        lists.for_each(|list| list.joined(someone));
    }

    /// A player comes back from another address.
    pub fn moved(&mut self, from: SocketAddr, to: SocketAddr) {
        if let Some(list) = self.own.remove(&from) {
            self.own.insert(to, list);
        }
        let lists = self.own.values_mut().chain([&mut self.by_server]);
        for mute in lists.flat_map(|list| &mut list.0) {
            let expected = mute.expected.iter_mut();
            expected.filter(|a| **a == from).for_each(|a| *a = to);
        }
    }

    pub fn left(&mut self, address: SocketAddr) {
        self.own.remove(&address);
    }

    /// Those who play come back from the same addresses, most of them with their numbers. So
    /// do those who are still expected since the change before.
    pub fn map_changes(&mut self, present: &[Someone], is_expected: impl Fn(SocketAddr) -> bool) {
        self.own
            .retain(|by, _| is_expected(*by) || present.iter().any(|player| player.address == *by));
        let lists = self.own.values_mut().chain([&mut self.by_server]);
        lists.for_each(|list| list.map_changes(present, &is_expected));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn someone(number: u32, address: &str) -> Someone {
        Someone {
            number,
            address: address.parse().unwrap(),
        }
    }

    #[test]
    fn a_mute_holds_for_all_who_come_later_from_the_address() {
        let [a, b] = [someone(1, "192.0.2.1:1"), someone(2, "192.0.2.1:2")];
        let elsewhere = someone(3, "192.0.2.2:1");
        let mut mutes = Mutes::default();
        mutes.set(a, true, &[a, b, elsewhere]);
        let later = someone(4, "192.0.2.1:3");
        let muted = |mutes: &Mutes| [a, b, elsewhere, later].map(|p| mutes.is_muted(p));
        assert_eq!(muted(&mutes), [true, false, false, true]);
        // Two can be muted, and only one gets free again.
        mutes.set(b, true, &[a, b, elsewhere, later]);
        mutes.set(a, false, &[]);
        assert_eq!(muted(&mutes), [false, true, false, false]);
        mutes.set(a, true, &[a, b]);
        // Whichever of their own games they are in when they are forgiven.
        mutes.set(later, false, &[]);
        assert_eq!(muted(&mutes), [false, true, false, false]);
    }

    #[test]
    fn after_a_change_of_the_map_the_same_ones_are_muted() {
        let [a, b] = [someone(1, "192.0.2.1:1"), someone(2, "192.0.2.1:2")];
        let listener = someone(3, "192.0.2.2:1");
        let mut mutes = Mutes::default();
        mutes.set(a, true, &[a, b, listener]);
        mutes.set_by(listener.address, b, true, &[a, b, listener]);
        mutes.map_changes(&[a, b, listener], |_| false);
        // They come back as someone new, in another order.
        let b = someone(4, "192.0.2.1:2");
        let a = someone(5, "192.0.2.1:1");
        for player in [b, a] {
            mutes.joined(player);
        }
        assert!(mutes.is_muted(a) && !mutes.is_muted(b));
        let own = |mutes: &Mutes, player| mutes.is_muted_by(listener.address, player);
        assert!(!own(&mutes, a) && own(&mutes, b));
        mutes.left(listener.address);
        assert!(!own(&mutes, b));
    }

    #[test]
    fn there_are_only_so_many() {
        let mut mutes = Mutes::default();
        for id in 0..2 * MAX_MUTES as u32 {
            let address = format!("198.51.{}.{}:1", id / 256, id % 256);
            mutes.set(someone(id, &address), true, &[]);
        }
        assert_eq!(mutes.by_server.0.len(), MAX_MUTES);
        assert!(!mutes.is_muted(someone(0, "198.51.0.0:1")));
    }
}
