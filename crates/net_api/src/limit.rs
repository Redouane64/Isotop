// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Limits on what strangers can make a program do, in a fixed amount of memory.

use std::hash::{BuildHasher, RandomState};
use std::net::{IpAddr, Ipv6Addr};
use std::time::Duration;

/// Addresses share these places by chance, so that forging many of them does
/// not take more memory.
const PLACES: usize = 4096;

/// So many at once, and so many per second in the long run.
#[derive(Clone, Copy)]
pub struct Rate {
    pub burst: f32,
    pub per_second: f32,
}

impl Rate {
    /// For an address that so many more people share. Each may need it twice at once,
    /// because whoever learns that a server has a password comes again.
    pub fn with_room_for(self, people: usize) -> Self {
        let times = 1.0 + 2.0 * people as f32 / self.burst;
        Self {
            burst: self.burst * times,
            per_second: self.per_second * times,
        }
    }
}

/// What is left of a rate.
#[derive(Clone)]
pub struct Allowance {
    left: f32,
    updated: Duration,
}

impl Allowance {
    pub fn new(rate: Rate, now: Duration) -> Self {
        Self {
            left: rate.burst,
            updated: now,
        }
    }

    pub fn take(&mut self, rate: Rate, now: Duration) -> bool {
        self.fill(rate, now);
        let allowed = self.left >= 1.0;
        if allowed {
            self.spend(1.0);
        }
        allowed
    }

    /// Adds what has come since the last time.
    pub fn fill(&mut self, rate: Rate, now: Duration) {
        let passed = now.saturating_sub(self.updated).as_secs_f32();
        self.left = (self.left + passed * rate.per_second).min(rate.burst);
        self.updated = now;
    }

    /// Less than nothing after more was spent than there was.
    pub fn left(&self) -> f32 {
        self.left
    }

    /// Takes this much even if it is not there.
    pub fn spend(&mut self, amount: f32) {
        self.left -= amount;
    }
}

/// Limits something for each address and for all of them together.
pub struct Limit {
    each: Rate,
    all: Rate,
    /// Random, so that nobody can choose addresses that share a place.
    hasher: RandomState,
    places: Vec<Allowance>,
    total: Allowance,
}

impl Limit {
    pub fn new(each: Rate, all: Rate) -> Self {
        Self {
            each,
            all,
            hasher: RandomState::new(),
            places: vec![Allowance::new(each, Duration::ZERO); PLACES],
            total: Allowance::new(all, Duration::ZERO),
        }
    }

    pub fn take(&mut self, address: IpAddr, now: Duration) -> bool {
        let place = self.place(address);
        // In this order, one address cannot use up what all share.
        self.places[place].take(self.each, now) && self.total.take(self.all, now)
    }

    /// Whether [`take`](Self::take) would be allowed now.
    pub fn has_room(&mut self, address: IpAddr, now: Duration) -> bool {
        let place = self.place(address);
        self.places[place].fill(self.each, now);
        self.total.fill(self.all, now);
        self.places[place].left() >= 1.0 && self.total.left() >= 1.0
    }

    fn place(&self, address: IpAddr) -> usize {
        self.hasher.hash_one(owner(address)) as usize % PLACES
    }
}

/// What one customer of an internet provider usually has: a single IPv4 address,
/// or all IPv6 addresses with the same first half.
pub fn owner(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => Ipv6Addr::from_bits(v6.to_bits() >> 64 << 64).into(),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: Rate = Rate {
        burst: 3.0,
        per_second: 2.0,
    };

    #[test]
    fn an_allowance_fills_up_again_but_not_beyond_its_burst() {
        let mut allowance = Allowance::new(RATE, Duration::ZERO);
        let mut taken = |millis| {
            let now = Duration::from_millis(millis);
            (0..10).filter(|_| allowance.take(RATE, now)).count()
        };
        assert_eq!(taken(0), 3);
        assert_eq!(taken(400), 0);
        assert_eq!(taken(1000), 2);
        assert_eq!(taken(60_000), 3);
        assert_eq!(taken(0), 0, "a clock that goes back gives nothing");
    }

    #[test]
    fn what_was_spent_too_much_has_to_come_back_first() {
        let mut allowance = Allowance::new(RATE, Duration::ZERO);
        allowance.spend(7.0);
        assert_eq!(allowance.left(), -4.0);
        assert!(!allowance.take(RATE, Duration::from_secs(2)));
        assert!(allowance.take(RATE, Duration::from_secs(3)));
    }

    #[test]
    fn one_address_cannot_use_up_what_all_share() {
        let all = Rate {
            burst: 5.0,
            per_second: 1.0,
        };
        let mut limit = Limit::new(RATE, all);
        let mut taken = |address: &str| {
            let address = address.parse().unwrap();
            let taken = (0..100).filter(|_| limit.take(address, Duration::ZERO));
            taken.count()
        };
        assert_eq!(taken("2001:db8::1"), 3);
        assert_eq!(taken("2001:db8::ffff:2"), 0, "the same customer");
        let others: usize = (0..50).map(|i| taken(&format!("198.51.100.{i}"))).sum();
        assert_eq!(others, 2, "the limit for all");
    }

    #[test]
    fn an_ipv4_address_is_the_same_on_an_ipv6_socket() {
        let owner = |address: &str| owner(address.parse().unwrap());
        assert_eq!(owner("::ffff:192.0.2.1"), owner("192.0.2.1"));
        assert_ne!(owner("::ffff:192.0.2.1"), owner("::ffff:192.0.2.2"));
    }
}
