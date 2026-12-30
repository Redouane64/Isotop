// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

/// Armor takes this part of any damage, as in Half-Life.
const TAKEN_BY_ARMOR: f32 = 0.8;
/// How much damage each point of armor takes.
const DAMAGE_PER_ARMOR: f32 = 2.0;

/// The health and armor of a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vitals {
    health: f32,
    armor: f32,
}

impl Default for Vitals {
    fn default() -> Self {
        Self {
            health: f32::from(Self::MAX),
            armor: 0.0,
        }
    }
}

impl Vitals {
    /// Of both health and armor.
    pub const MAX: u8 = 100;

    /// Whole points, and 0 only for the dead.
    pub fn health(&self) -> u8 {
        whole(self.health)
    }

    /// Whole points, and 0 only if nothing is left.
    pub fn armor(&self) -> u8 {
        whole(self.armor)
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }

    /// Damage that armor helps against. Only positive amounts of anything count,
    /// and nothing happens to the dead.
    pub fn hurt(&mut self, amount: f32) {
        if amount > 0.0 && !self.is_dead() {
            let taken = (amount * TAKEN_BY_ARMOR).min(self.armor * DAMAGE_PER_ARMOR);
            self.armor -= taken / DAMAGE_PER_ARMOR;
            self.hurt_through_armor(amount - taken);
        }
    }

    /// Damage that armor doesn't help against, such as that of a fall.
    pub fn hurt_through_armor(&mut self, amount: f32) {
        if amount > 0.0 {
            self.health = (self.health - amount).max(0.0);
        }
    }

    /// Returns how much was missing and is back.
    pub fn heal(&mut self, amount: f32) -> f32 {
        let added = self.addition(self.health, amount);
        self.health += added;
        added
    }

    /// Adds armor. Returns how much fitted.
    pub fn charge(&mut self, amount: f32) -> f32 {
        let added = self.addition(self.armor, amount);
        self.armor += added;
        added
    }

    fn addition(&self, to: f32, amount: f32) -> f32 {
        match amount > 0.0 && !self.is_dead() {
            true => amount.min(f32::from(Self::MAX) - to),
            false => 0.0,
        }
    }
}

/// Rounds up, except for what is only there because numbers are not exact.
fn whole(points: f32) -> u8 {
    match points > 0.0 {
        true => (points - 0.001).ceil().max(1.0) as u8,
        false => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::Vitals;

    fn with_armor(armor: f32) -> Vitals {
        let mut vitals = Vitals::default();
        assert_eq!(vitals.charge(armor), armor);
        vitals
    }

    #[test]
    fn armor_takes_most_of_the_damage_until_it_is_used_up() {
        for (armor, damage, left) in [
            (0.0, 30.0, (70, 0)),
            (100.0, 10.0, (98, 96)),
            // Two points take 4 of the 8 that they should.
            (2.0, 10.0, (94, 0)),
            (100.0, 1000.0, (0, 0)),
            (100.0, f32::INFINITY, (0, 0)),
        ] {
            let mut vitals = with_armor(armor);
            vitals.hurt(damage);
            assert_eq!((vitals.health(), vitals.armor()), left, "{armor} {damage}");
        }
        let mut vitals = with_armor(50.0);
        vitals.hurt_through_armor(40.0);
        assert_eq!((vitals.health(), vitals.armor()), (60, 50));
    }

    #[test]
    fn only_what_is_missing_can_be_added() {
        let mut vitals = with_armor(90.0);
        assert_eq!(vitals.charge(15.0), 10.0);
        assert_eq!(vitals.heal(15.0), 0.0);
        vitals.hurt_through_armor(20.0);
        assert_eq!(vitals.heal(15.0), 15.0);
        assert_eq!(vitals.heal(15.0), 5.0);
        for nonsense in [-5.0, f32::NAN] {
            vitals.hurt(nonsense);
            assert_eq!(vitals.charge(nonsense), 0.0);
        }
        assert_eq!((vitals.health(), vitals.armor()), (100, 100));
    }

    #[test]
    fn nothing_brings_back_the_dead_and_almost_dead_is_alive() {
        let mut vitals = Vitals::default();
        vitals.hurt(99.9999);
        assert_eq!((vitals.health(), vitals.is_dead()), (1, false));
        vitals.hurt(1.0);
        assert!(vitals.is_dead());
        assert_eq!((vitals.heal(50.0), vitals.charge(50.0)), (0.0, 0.0));
        assert_eq!((vitals.health(), vitals.armor()), (0, 0));
    }
}
