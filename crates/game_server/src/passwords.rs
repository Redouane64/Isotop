// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Passwords of the server, and how often someone can guess them.

use net_api::limit::{Limit, Rate};
use siphasher::sip::SipHasher24;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::net::SocketAddr;
use std::time::Duration;

/// Wrong passwords. People mistype a few times.
const GUESSES: Rate = Rate {
    burst: 5.0,
    per_second: 0.1,
};
const ALL_GUESSES: Rate = Rate {
    burst: 100.0,
    per_second: 5.0,
};

/// The last wrong passwords that can be repeated without counting again.
const REMEMBERED: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    Right,
    Wrong,
    /// It wasn't even looked at, because too many were wrong before.
    Wait,
}

pub struct Password {
    /// What it opens, for the log.
    what: &'static str,
    /// Comparing hashes with a secret key tells nobody how much of a guess was right.
    key: [u8; 16],
    /// `None` if there is no password.
    hash: Option<u64>,
    guesses: Limit,
    /// Who sent it, and its hash. A packet is repeated until the answer arrives.
    wrong: VecDeque<((SocketAddr, u64), u64)>,
}

impl Password {
    /// There is none yet. Nobody else must know the key.
    pub fn new(what: &'static str, key: [u8; 16]) -> Self {
        Self {
            what,
            key,
            hash: None,
            guesses: Limit::new(GUESSES, ALL_GUESSES),
            wrong: VecDeque::new(),
        }
    }

    pub fn set(&mut self, password: Option<&str>) {
        self.hash = password.map(|password| self.hash_of(password));
        self.wrong.clear();
    }

    pub fn is_set(&self) -> bool {
        self.hash.is_some()
    }

    fn hash_of(&self, password: &str) -> u64 {
        let mut hasher = SipHasher24::new_with_key(&self.key);
        password.hash(&mut hasher);
        hasher.finish()
    }

    /// For an address that is confirmed, with the number that stands for one conversation.
    /// Without a password, everything is right.
    pub fn check(&mut self, given: &str, who: (SocketAddr, u64), now: Duration) -> Checked {
        let Some(hash) = self.hash else {
            return Checked::Right;
        };
        let given = self.hash_of(given);
        if self.wrong.contains(&(who, given)) {
            return Checked::Wrong;
        }
        let from = who.0.ip();
        if !self.guesses.has_room(from, now) {
            return Checked::Wait;
        }
        if given == hash {
            return Checked::Right;
        }
        self.guesses.take(from, now);
        self.wrong.truncate(REMEMBERED - 1);
        self.wrong.push_front((who, given));
        // The limit also keeps this from filling the log.
        tracing::warn!(what = self.what, "wrong password");
        Checked::Wrong
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_some_wrong_passwords_even_the_right_one_has_to_wait() {
        let mut password = Password::new("test", [7; 16]);
        password.set(Some("right"));
        let [one, other] = ["192.0.2.1:1", "192.0.2.2:1"].map(|a| a.parse().unwrap());
        let mut conversation = 0;
        let mut check = |given, from, seconds| {
            conversation += 1;
            let now = Duration::from_secs(seconds);
            password.check(given, (from, conversation), now)
        };
        for _ in 0..100 {
            assert_eq!(check("right", one, 0), Checked::Right);
        }
        for _ in 0..5 {
            assert_eq!(check("wrong", one, 0), Checked::Wrong);
        }
        assert_eq!(check("wrong", one, 0), Checked::Wait);
        assert_eq!(check("right", one, 9), Checked::Wait);
        assert_eq!(check("right", other, 9), Checked::Right);
        assert_eq!(check("wrong", one, 20), Checked::Wrong);
        assert_eq!(check("right", one, 40), Checked::Right);
    }

    /// Otherwise many addresses could guess faster. `docs/multiplayer-security.md` says what
    /// this costs.
    #[test]
    fn many_addresses_have_one_limit_together() {
        let mut password = Password::new("test", [7; 16]);
        password.set(Some("right"));
        let mut check = |given, subnet: u16, seconds| {
            let from = ([0x2001, 0xdb8, 0, subnet, 0, 0, 0, 1], 1).into();
            password.check(given, (from, 1), Duration::from_secs(seconds))
        };
        let guesses = (0..1000).filter(|&i| check("wrong", i, 0) == Checked::Wrong);
        assert_eq!(guesses.count(), 100);
        assert_eq!(check("right", 2000, 0), Checked::Wait);
        assert_eq!(check("right", 2000, 1), Checked::Right);
    }

    #[test]
    fn only_the_same_password_in_the_same_conversation_is_a_repeat() {
        let mut password = Password::new("test", [7; 16]);
        password.set(Some("right"));
        let from = "192.0.2.1:1".parse().unwrap();
        let mut check = |given: &str| password.check(given, (from, 1), Duration::ZERO);
        for i in 0..5 {
            for _ in 0..3 {
                assert_eq!(check(&i.to_string()), Checked::Wrong);
            }
        }
        assert_eq!(check("0"), Checked::Wrong);
        assert_eq!(check("right"), Checked::Wait);
        // What was wrong can become right.
        password.set(Some("0"));
        let later = Duration::from_secs(20);
        assert_eq!(password.check("0", (from, 1), later), Checked::Right);
    }
}
