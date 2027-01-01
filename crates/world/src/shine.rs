// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, World};

/// How bright the lights of an entity are, again and again: a letter for each tenth of a
/// second, from `a` for dark to `z` for as bright as the map says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shine(String);

impl Shine {
    /// Letters.
    pub const MAX_LENGTH: usize = 32;
    /// Each second.
    pub const LETTERS: f64 = 10.0;

    /// It can come from a stranger.
    pub fn new(letters: &str) -> Result<Self, String> {
        let is_right = (1..=Self::MAX_LENGTH).contains(&letters.len())
            && letters.bytes().all(|letter| letter.is_ascii_lowercase());
        match is_right {
            true => Ok(Self(letters.into())),
            false => Err(format!(
                "how a light shines needs 1 to {} letters from a (dark) to z (bright)",
                Self::MAX_LENGTH
            )),
        }
    }

    pub fn dark() -> Self {
        Self("a".into())
    }

    pub fn letters(&self) -> &str {
        &self.0
    }

    /// The share of its light after so many seconds, from any start that is the same for
    /// everyone: 0 is dark, and 1 as bright as the map says.
    pub fn at(&self, seconds: f64) -> f32 {
        let letters = self.0.as_bytes();
        let step = (seconds.max(0.0) * Self::LETTERS) as u64 % letters.len() as u64;
        f32::from(letters[step as usize] - b'a') / f32::from(b'z' - b'a')
    }
}

/// As bright as the map says.
impl Default for Shine {
    fn default() -> Self {
        Self("z".into())
    }
}

impl World {
    /// Changes the lights that the map gives to an entity. Without any, nobody sees a
    /// difference.
    pub fn set_shine(&mut self, id: EntityId, shine: Shine) -> Result<(), Error> {
        self.entity(id)?;
        match shine == Shine::default() {
            true => self.shines.remove(&id),
            false => self.shines.insert(id, shine),
        };
        Ok(())
    }

    /// How the lights of an entity shine. Those of one that was removed are dark.
    pub fn shine(&self, id: EntityId) -> Shine {
        match self.contains(id) {
            true => self.shines.get(&id).cloned().unwrap_or_default(),
            false => Shine::dark(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_say_how_bright_it_is() {
        let shine = Shine::new("az").unwrap();
        assert_eq!(
            [0.0, 0.11, 0.2, 7.35].map(|t| shine.at(t)),
            [0.0, 1.0, 0.0, 1.0]
        );
        assert_eq!(Shine::default().at(f64::MAX), 1.0);
        assert!((Shine::new("m").unwrap().at(-1.0) - 0.48).abs() < 1e-6);
        for wrong in ["", "A", "a b", "é", &"a".repeat(Shine::MAX_LENGTH + 1)] {
            assert!(Shine::new(wrong).is_err(), "{wrong:?}");
        }
    }
}
