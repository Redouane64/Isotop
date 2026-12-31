// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::MAX_COORDINATE;
use glam::Vec3;

/// On each axis. Enough to get from one end of the largest map to the other.
const MAX_PLACE: f32 = 2.0 * MAX_COORDINATE;
/// Slower than this would take longer than any game.
const MIN_PER_TICK: f32 = 1e-4;
/// Faster ones could jump over a player without touching them.
const MAX_PER_TICK: f32 = 0.6;

/// Where a door, a lift or anything else that moves is at every tick: on a
/// straight line at an even speed, then at its end. The client and the server
/// calculate each place from this, so that it only has to be sent when it
/// changes, and the client can tell where it will be.
///
/// Places are distances from where the map puts it, and always in reach of the
/// map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    from: Vec3,
    to: Vec3,
    start: u32,
    ticks: u32,
}

impl Default for Motion {
    fn default() -> Self {
        Self::still(Vec3::ZERO)
    }
}

impl Motion {
    pub fn still(at: Vec3) -> Self {
        let at = in_reach(at);
        Self {
            from: at,
            to: at,
            start: 0,
            ticks: 0,
        }
    }

    /// Where nobody can see or touch it, for shapes that are hidden or whose entity was removed.
    pub fn gone() -> Self {
        Self::still(Vec3::splat(-MAX_PLACE))
    }

    /// Like `gone`, for something that broke here during this tick. Unlike other
    /// motions it never forgets its past, so whoever hears of it late still
    /// learns when and where.
    pub fn broken(at: Vec3, tick: u32) -> Self {
        Self {
            from: in_reach(at),
            start: tick.saturating_sub(1),
            ticks: 1,
            ..Self::gone()
        }
    }

    /// Where and at which tick it broke, for a motion from `broken`. No other
    /// gets that far in one tick.
    pub fn broke(self) -> Option<(Vec3, u32)> {
        let is_broken = self.to == Self::gone().to && self.ticks == 1;
        is_broken.then_some((self.from, self.start.saturating_add(1)))
    }

    /// `None` if it takes no time or leads too far away.
    pub fn new(from: Vec3, to: Vec3, start: u32, ticks: u32) -> Option<Self> {
        let valid = ticks > 0 && from == in_reach(from) && to == in_reach(to);
        valid.then_some(Self {
            from,
            to,
            start,
            ticks,
        })
    }

    /// From where it is at tick `start` to another place, this many metres a tick.
    ///
    /// For something that stands still, `start` can be in the future. Players
    /// who hear of it in time see it start smoothly.
    pub fn towards(self, start: u32, to: Vec3, per_tick: f32) -> Self {
        let (from, to) = (self.at(start), in_reach(to));
        // Also when it is not a number.
        let per_tick = if per_tick > MIN_PER_TICK {
            per_tick.min(MAX_PER_TICK)
        } else {
            MIN_PER_TICK
        };
        Self {
            from,
            to,
            start,
            // Rounding must not add a tick.
            ticks: (from.distance(to) / per_tick - 0.01).ceil().max(1.0) as u32,
        }
    }

    pub fn at(self, tick: u32) -> Vec3 {
        let passed = tick.saturating_sub(self.start);
        if passed >= self.ticks {
            self.to
        } else {
            self.from.lerp(self.to, passed as f32 / self.ticks as f32)
        }
    }

    /// Whether it has left the place where it starts.
    pub fn has_started(self, tick: u32) -> bool {
        tick > self.start
    }

    pub fn has_arrived(self, tick: u32) -> bool {
        tick.saturating_sub(self.start) >= self.ticks
    }

    /// Where it ends.
    pub fn end(self) -> Vec3 {
        self.to
    }

    /// Where and when it starts, and how many ticks it takes. `None` for
    /// something that stands still.
    pub fn path(self) -> Option<(Vec3, u32, u32)> {
        (self.ticks > 0).then_some((self.from, self.start, self.ticks))
    }

    /// The same way at the same time, but this far from it.
    pub fn beside(self, off: Vec3) -> Self {
        Self {
            from: in_reach(self.from + off),
            to: in_reach(self.to + off),
            ..self
        }
    }

    /// The same from `tick` on, without a past that no longer matters.
    pub fn since(self, tick: u32) -> Self {
        if self.has_arrived(tick) && self.broke().is_none() {
            Self::still(self.to)
        } else {
            self
        }
    }
}

/// Also turns "not a number" into a place.
fn in_reach(place: Vec3) -> Vec3 {
    Vec3::from_array(place.to_array().map(|n| {
        if n.is_nan() {
            0.0
        } else {
            n.clamp(-MAX_PLACE, MAX_PLACE)
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_is_even_and_ends_exactly() {
        let up = Vec3::Z * 3.0;
        let motion = Motion::still(Vec3::ZERO).towards(100, up, 0.05);
        assert_eq!(motion.at(100), Vec3::ZERO);
        assert_eq!(motion.at(99), Vec3::ZERO);
        assert!(!motion.has_started(100) && motion.has_started(101));
        assert!((motion.at(130).z - 1.5).abs() < 1e-5);
        assert!(!motion.has_arrived(159) && motion.has_arrived(160));
        assert_eq!(motion.at(160), up);
        assert_eq!(motion.at(u32::MAX), up);
        assert_eq!(motion.since(159), motion);
        assert_eq!(motion.since(160), Motion::still(up));

        // Turning around starts where it is.
        let back = motion.towards(130, Vec3::ZERO, 0.05);
        assert_eq!(back.at(130), motion.at(130));
        assert_eq!(back.at(160), Vec3::ZERO);
    }

    #[test]
    fn what_broke_remembers_when_and_where() {
        let place = Vec3::new(1.0, 2.0, 3.0);
        let broken = Motion::broken(place, 50);
        assert_eq!(broken.at(49), place);
        assert_eq!(broken.at(50), Motion::gone().end());
        assert_eq!(broken.since(9000).broke(), Some((place, 50)));
        assert_eq!(Motion::gone().broke(), None);
        let far = Motion::still(place).towards(50, Motion::gone().end(), 1e30);
        assert_eq!(far.broke(), None);
    }

    #[test]
    fn no_number_leads_out_of_reach() {
        let places = [f32::NAN, f32::INFINITY, -1e30, 1.0].map(Vec3::splat);
        for place in places {
            for speed in [f32::NAN, f32::INFINITY, -1.0, 0.0, 1e-30, 1e30] {
                let motion = Motion::still(places[3]).towards(u32::MAX - 5, place, speed);
                for tick in [0, u32::MAX - 5, u32::MAX - 4, u32::MAX] {
                    let at = motion.at(tick);
                    assert!(at.is_finite() && at.abs().max_element() <= 2000.0);
                }
                if let Some((from, start, ticks)) = motion.path() {
                    assert_eq!(Motion::new(from, motion.end(), start, ticks), Some(motion));
                }
            }
        }
        assert_eq!(Motion::new(Vec3::ZERO, Vec3::X, 5, 0), None);
        assert_eq!(Motion::new(Vec3::ZERO, places[0], 5, 1), None);
        assert_eq!(Motion::new(Vec3::splat(3000.0), Vec3::ZERO, 5, 1), None);
    }
}
