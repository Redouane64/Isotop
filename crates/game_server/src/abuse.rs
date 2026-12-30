// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Limits on what strangers can make the server do, in a fixed amount of memory.

use std::hash::{BuildHasher, RandomState};
use std::net::{IpAddr, Ipv6Addr};
use std::time::Duration;

/// Addresses share these places by chance, so that forging many of them does
/// not take more memory.
const PLACES: usize = 4096;
/// A wave of abuse has ended when this long passes without any.
const WAVE_PAUSE: Duration = Duration::from_secs(5);
/// A wave that goes on is reported this often.
const WAVE_LENGTH: Duration = Duration::from_secs(600);
/// Fewer dropped packets than this also happen without any abuse.
const WAVE_SIZE: u64 = 100;

/// So many at once, and so many per second in the long run.
#[derive(Clone, Copy)]
pub struct Rate {
    pub burst: f32,
    pub per_second: f32,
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
        let passed = now.saturating_sub(self.updated).as_secs_f32();
        self.left = (self.left + passed * rate.per_second).min(rate.burst);
        self.updated = now;
        let allowed = self.left >= 1.0;
        if allowed {
            self.left -= 1.0;
        }
        allowed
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
        let place = self.hasher.hash_one(owner(address)) as usize % PLACES;
        // In this order, one address cannot use up what all share.
        self.places[place].take(self.each, now) && self.total.take(self.all, now)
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

/// Why a packet had no effect.
#[derive(Clone, Copy, Debug)]
pub enum Dropped {
    /// Not a packet of this protocol.
    Malformed,
    /// No real client sends this.
    Impossible,
    /// The token or session is wrong or too old.
    Unknown,
    /// Over a limit.
    Excessive,
    /// An answer that the system refused to send.
    Unsent,
}

/// Counts dropped packets, to report many of them as one event. It says nothing
/// about who sent them: that is personal data, and often forged.
#[derive(Default)]
pub struct Wave {
    /// When it started and when the last packet was dropped.
    times: Option<(Duration, Duration)>,
    counts: [u64; 5],
}

impl Wave {
    pub fn count(&mut self, reason: Dropped, now: Duration) {
        self.counts[reason as usize] += 1;
        self.times = Some((self.times.map_or(now, |(start, _)| start), now));
    }

    pub fn report_if_over(&mut self, now: Duration) {
        let over = self.times.is_some_and(|(start, last)| {
            now.saturating_sub(last) >= WAVE_PAUSE || now.saturating_sub(start) >= WAVE_LENGTH
        });
        if over {
            self.report();
        }
    }

    pub fn report(&mut self) {
        let Self { times, counts } = std::mem::take(self);
        let Some((start, last)) = times else { return };
        let seconds = last.saturating_sub(start).as_secs();
        let [malformed, impossible, unknown, excessive, unsent] = counts;
        macro_rules! event {
            ($level:ident) => {
                tracing::$level!(
                    seconds,
                    malformed,
                    impossible,
                    unknown,
                    excessive,
                    unsent,
                    "dropped packets"
                )
            };
        }
        match counts.iter().sum::<u64>() >= WAVE_SIZE {
            true => event!(warn),
            false => event!(debug),
        }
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
