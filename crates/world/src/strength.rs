// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, World};

/// How strong the forces and currents are that an entity switches, compared with what the
/// map says: 1 is the same, 0 is nothing, and less than 0 goes the other way. It changes
/// evenly from one strength to another, so everyone who knows it can calculate it for any
/// tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    from: f32,
    to: f32,
    start: u32,
    /// How long it takes. With 0, it happens at once at `start`.
    ticks: u16,
}

/// As strong as the map says.
impl Default for Strength {
    fn default() -> Self {
        Self {
            from: 1.0,
            to: 1.0,
            start: 0,
            ticks: 0,
        }
    }
}

impl Strength {
    /// In seconds.
    pub const MAX_TIME: f64 = 600.0;
    /// A change begins so many seconds after it is decided. By then even distant players know
    /// about it, and feel it at the right moment.
    pub const NOTICE: f64 = 0.25;

    /// The numbers can come from a stranger. Strengths are from -1 to 1.
    pub fn new(from: f32, to: f32, start: u32, ticks: u16) -> Result<Self, String> {
        // False for what is not a number.
        match [from, to].iter().all(|n| (-1.0..=1.0).contains(n)) {
            true => Ok(Self {
                from,
                to,
                start,
                ticks,
            }),
            false => Err("a strength is from -1 to 1".into()),
        }
    }

    /// Always this.
    pub fn steady(strength: f32) -> Result<Self, String> {
        Self::new(strength, strength, 0, 0)
    }

    pub fn at(&self, tick: u32) -> f32 {
        let passed = tick.saturating_sub(self.start);
        if tick < self.start {
            self.from
        } else if passed >= self.ticks.into() {
            self.to
        } else {
            self.from + (self.to - self.from) * (passed as f32 / f32::from(self.ticks))
        }
    }

    pub fn from(&self) -> f32 {
        self.from
    }

    /// What it is in the end.
    pub fn to(&self) -> f32 {
        self.to
    }

    pub fn start(&self) -> u32 {
        self.start
    }

    pub fn ticks(&self) -> u16 {
        self.ticks
    }
}

impl World {
    /// Changes how strong the forces and currents are that an entity switches, at once.
    /// Without any, nobody feels a difference.
    pub fn set_strength(&mut self, id: EntityId, strength: Strength) -> Result<(), Error> {
        self.entity(id)?;
        match strength == Strength::default() {
            true => self.strengths.remove(&id),
            false => self.strengths.insert(id, strength),
        };
        Ok(())
    }

    /// The same, but it takes so many seconds, after [`Strength::NOTICE`]. Asking again for
    /// what it already does changes nothing.
    ///
    /// A new goal before the last change has begun doesn't put that off, and one during a slow
    /// change turns it around at once. So it gets somewhere even if the goal is always another.
    pub fn change_strength(&mut self, id: EntityId, to: f32, seconds: f64) -> Result<(), Error> {
        let old = self.strength(id);
        if !(0.0..=Strength::MAX_TIME).contains(&seconds) {
            let most = Strength::MAX_TIME;
            let why = format!("a strength can take from 0 to {most} seconds to change");
            return Err(Error::Logic(why));
        }
        if old.to == to {
            self.entity(id)?;
            return Ok(());
        }
        let tick = self.tick();
        let steps = |seconds: f64| (seconds / self.step_length().as_secs_f64()).round() as u32;
        let ticks = steps(seconds).min(u16::MAX.into()) as u16;
        let is_changing = tick
            .checked_sub(old.start)
            .is_some_and(|t| t < old.ticks.into());
        let start = match is_changing && ticks > 0 {
            true => tick,
            false => tick.saturating_add(steps(Strength::NOTICE)),
        };
        let start = match old.start > tick {
            true => start.min(old.start),
            false => start,
        };
        let new = Strength::new(old.at(tick), to, start, ticks).map_err(Error::Logic)?;
        self.set_strength(id, new)
    }

    /// How strong the forces and currents are that an entity switches. Those of one that was
    /// removed do nothing.
    pub fn strength(&self, id: EntityId) -> Strength {
        match self.contains(id) {
            true => self.strengths.get(&id).copied().unwrap_or_default(),
            false => Strength {
                from: 0.0,
                to: 0.0,
                start: 0,
                ticks: 0,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityType, EntityTypes};
    use std::time::Duration;

    #[test]
    fn a_strength_changes_evenly_between_two_ticks() {
        let strength = Strength::new(1.0, -1.0, 10, 4).unwrap();
        let all = [0, 10, 11, 12, 14, u32::MAX].map(|tick| strength.at(tick));
        assert_eq!(all, [1.0, 1.0, 0.5, 0.0, -1.0, -1.0]);
        let at_once = Strength::new(0.5, 0.0, 10, 0).unwrap();
        assert_eq!([9, 10].map(|tick| at_once.at(tick)), [0.5, 0.0]);
        for wrong in [1.1, -1.1, f32::NAN, f32::INFINITY] {
            assert!(Strength::steady(wrong).is_err());
            assert!(Strength::new(0.0, wrong, 0, 0).is_err());
        }
    }

    #[test]
    fn a_change_goes_on_from_the_strength_of_now() {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("fan", "")).unwrap();
        let mut world = World::new(types, Duration::from_millis(50));
        let fan = world.create("fan").unwrap();
        assert_eq!(world.strength(fan), Strength::default());
        // Five ticks of notice, and ten for the change.
        world.change_strength(fan, 0.0, 0.5).unwrap();
        let first = world.strength(fan);
        assert_eq!([5, 10, 15].map(|tick| first.at(tick)), [1.0, 0.5, 0.0]);
        for _ in 0..10 {
            world.step();
            // Nobody has to remember whether they have asked before.
            world.change_strength(fan, 0.0, 9.0).unwrap();
        }
        assert_eq!(world.strength(fan), first);
        world.change_strength(fan, 1.0, 0.0).unwrap();
        let back = world.strength(fan);
        assert_eq!([10, 14, 15].map(|tick| back.at(tick)), [0.5, 0.5, 1.0]);
        world.set_strength(fan, first).unwrap();
        world.change_strength(fan, 1.0, 0.5).unwrap();
        let turned = world.strength(fan);
        assert_eq!([10, 15, 20].map(|tick| turned.at(tick)), [0.5, 0.75, 1.0]);
        // Who asks for something else at every step gets there too.
        for seconds in [0.0, 0.5] {
            world
                .set_strength(fan, Strength::steady(1.0).unwrap())
                .unwrap();
            for i in 0..40 {
                world.step();
                let to = -0.5 - 0.01 * i as f32;
                world.change_strength(fan, to, seconds).unwrap();
            }
            assert!(world.strength(fan).at(world.tick()) < 0.0, "{seconds}");
        }
        for (to, seconds) in [(2.0, 0.0), (f32::NAN, 0.0), (0.0, -1.0), (0.0, 601.0)] {
            assert!(world.change_strength(fan, to, seconds).is_err());
        }
        world.remove(fan).unwrap();
        assert_eq!(world.strength(fan).at(0), 0.0);
        assert!(world.change_strength(fan, 1.0, 0.0).is_err());
    }
}
