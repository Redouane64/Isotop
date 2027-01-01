// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Passwords of the server, and how often someone can guess them.

use net_api::limit::{Limit, Rate};
use siphasher::sip::SipHasher24;
use std::hash::{Hash, Hasher};
use std::net::IpAddr;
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
}

impl Password {
    /// There is none yet. Nobody else must know the key.
    pub fn new(what: &'static str, key: [u8; 16]) -> Self {
        Self {
            what,
            key,
            hash: None,
            guesses: Limit::new(GUESSES, ALL_GUESSES),
        }
    }

    pub fn set(&mut self, password: Option<&str>) {
        self.hash = password.map(|password| self.hash_of(password));
    }

    pub fn is_set(&self) -> bool {
        self.hash.is_some()
    }

    fn hash_of(&self, password: &str) -> u64 {
        let mut hasher = SipHasher24::new_with_key(&self.key);
        password.hash(&mut hasher);
        hasher.finish()
    }

    /// For an address that is confirmed. Without a password, everything is right.
    pub fn check(&mut self, given: &str, from: IpAddr, now: Duration) -> Checked {
        let Some(hash) = self.hash else {
            return Checked::Right;
        };
        if !self.guesses.has_room(from, now) {
            return Checked::Wait;
        }
        if self.hash_of(given) == hash {
            return Checked::Right;
        }
        self.guesses.take(from, now);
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
        let [one, other] = ["192.0.2.1", "192.0.2.2"].map(|a| a.parse().unwrap());
        let mut check = |given, from, seconds| {
            let now = Duration::from_secs(seconds);
            password.check(given, from, now)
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
}
