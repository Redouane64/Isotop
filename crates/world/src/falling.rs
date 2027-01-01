// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players who have gone limp, and bodies left behind. When that happens, and what it means,
//! is up to logic. The program that runs the world lets them fall, and tells it where they
//! are.

use crate::control::is_near;
use crate::{Arrival, MAX_PUSH, PlayerId, World};
use glam::{Vec2, Vec3};
use physics_api::{PlayerState, STANDING_HEIGHT};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// Bodies that are left behind at the same time. With one more, the oldest goes.
pub const MAX_LEFT: usize = 16;
/// How long one of them can stay, in seconds.
pub const MAX_LEFT_SECONDS: f32 = 600.0;
/// Pushes that count in one step.
const MAX_FALLS: usize = 1024;

/// How far from the middle of their body someone can stand up, in metres.
const RINGS: [f32; 4] = [0.0, 0.35, 0.7, 1.0];
/// Places to try on each ring.
const PLACES: usize = 8;
/// How far above the floor to try, for slopes and steps.
const ABOVE: [f32; 4] = [0.01, 0.15, 0.3, 0.6];

/// What logic wants from whatever lets bodies fall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fall {
    /// Goes limp, or gets a push if they have fallen already.
    Down {
        player: PlayerId,
        /// In metres a second, on top of their own speed.
        push: Vec3,
        /// Only the part nearest to this place gets the push. Otherwise all do.
        at: Option<Vec3>,
    },
    /// Stands where the world has them now.
    Up { player: PlayerId },
    /// Leaves a body behind that looks as the player does now, and belongs to nobody.
    Left {
        player: PlayerId,
        /// Where they were then, and their yaw and pitch. Logic may put them somewhere else
        /// in the same step.
        state: PlayerState,
        look: [f32; 2],
        seconds: f32,
        push: Vec3,
        at: Option<Vec3>,
    },
}

#[derive(Default)]
pub(crate) struct Falling {
    is_possible: bool,
    /// Since the last step began, in order.
    falls: Vec<Fall>,
    /// The middle of the body of everyone who has fallen.
    fallen: BTreeMap<PlayerId, Vec3>,
}

impl Falling {
    pub(crate) fn begin_step(&mut self) {
        self.falls.clear();
    }

    pub(crate) fn keep(&mut self, is_there: impl Fn(&PlayerId) -> bool) {
        self.fallen.retain(|id, _| is_there(id));
    }

    pub(crate) fn is_fallen(&self, player: PlayerId) -> bool {
        self.fallen.contains_key(&player)
    }

    /// For someone who stands again. Nothing happens to all others.
    pub(crate) fn stand(&mut self, player: PlayerId) {
        // Never too many: each needs a fall before, or is the first of this player.
        if self.fallen.remove(&player).is_some() {
            self.falls.push(Fall::Up { player });
        }
    }
}

impl World {
    /// Whether anything can fall at all. The program that runs the world says so if it has
    /// something that calculates it.
    pub fn set_falling(&mut self, is_possible: bool) {
        self.falling.is_possible = is_possible;
    }

    /// Whether the program can also let things [fall and turn freely](crate::Free).
    pub fn has_simulation(&self) -> bool {
        self.falling.is_possible
    }

    /// Lets a player go limp, or pushes one who has fallen already. `push` is in metres a
    /// second, on top of their own speed. With `at`, it is a blow to the part nearest to
    /// that place, and otherwise all parts get it. Returns whether they have fallen now.
    pub fn fall(&mut self, player: PlayerId, push: Vec3, at: Option<Vec3>) -> bool {
        let Some(push) = self.checked(push, at) else {
            return false;
        };
        let Some(body) = self.player(player).map(|player| player.state.bounds()) else {
            return false;
        };
        if self.falling.falls.len() >= MAX_FALLS {
            return self.falling.is_fallen(player);
        }
        self.falling.falls.push(Fall::Down { player, push, at });
        let middle = (body.min + body.max) / 2.0;
        self.falling.fallen.entry(player).or_insert(middle);
        true
    }

    /// Lets a player who has fallen stand up at the nearest place with room, at most a metre
    /// from the middle of their body and not behind a wall. Returns `false`, and changes
    /// nothing, if there is none or if they have not fallen.
    pub fn rise(&mut self, player: PlayerId) -> bool {
        let Some(feet) = self.place_to_rise(player) else {
            return false;
        };
        let arrival = Arrival {
            feet,
            yaw: None,
            keeps_speed: false,
        };
        self.put_player(player, arrival)
    }

    /// The middle of the body of a player who has fallen.
    pub fn fallen(&self, player: PlayerId) -> Option<Vec3> {
        self.falling.fallen.get(&player).copied()
    }

    /// Leaves a body behind that looks as the player does now, for some seconds. It belongs
    /// to nobody. `push` and `at` are as for [`fall`](Self::fall). Returns whether there is
    /// one.
    pub fn leave_body(
        &mut self,
        player: PlayerId,
        seconds: f32,
        push: Vec3,
        at: Option<Vec3>,
    ) -> bool {
        let Some(push) = self.checked(push, at) else {
            return false;
        };
        let is_possible = (0.0..=MAX_LEFT_SECONDS).contains(&seconds);
        let known = self.player(player).filter(|_| is_possible);
        let Some((state, look)) = known.map(|p| (p.state, [p.yaw, p.pitch()])) else {
            return false;
        };
        let falls = &mut self.falling.falls;
        let is_left = |fall: &Fall| matches!(fall, Fall::Left { .. });
        if falls.iter().filter(|fall| is_left(fall)).count() >= MAX_LEFT
            && let Some(oldest) = falls.iter().position(is_left)
        {
            falls.remove(oldest);
        }
        falls.push(Fall::Left {
            player,
            state,
            look,
            seconds,
            push,
            at,
        });
        true
    }

    /// What logic asked for since the last step began, in order.
    pub fn falls(&self) -> &[Fall] {
        &self.falling.falls
    }

    /// The program that runs the world tells it after each step who has fallen, and where the
    /// middle of their body is. All others stand.
    pub fn set_fallen(&mut self, fallen: BTreeMap<PlayerId, Vec3>) {
        self.falling.fallen = fallen;
    }

    /// The push within its limits. `None` if nothing can fall or a number makes no sense.
    fn checked(&self, push: Vec3, at: Option<Vec3>) -> Option<Vec3> {
        let is_possible =
            self.falling.is_possible && push.is_finite() && at.is_none_or(|at| at.is_finite());
        // In two steps, because the length of a huge one is infinite.
        let most = Vec3::splat(MAX_PUSH);
        is_possible.then(|| push.clamp(-most, most).clamp_length_max(MAX_PUSH))
    }

    fn place_to_rise(&self, player: PlayerId) -> Option<Vec3> {
        let middle = self.fallen(player).filter(|middle| is_near(*middle))?;
        let is_free = |from, to| self.first_shape(from, to).is_none();
        let mut places = Vec::new();
        for radius in RINGS {
            let count = if radius == 0.0 { 1 } else { PLACES };
            for i in 0..count {
                let aside = Vec2::from_angle(i as f32 * TAU / PLACES as f32) * radius;
                let place = middle + aside.extend(0.0);
                if !is_free(middle, place) {
                    continue;
                }
                // In the air, the middle stays where it is.
                let low = place - Vec3::Z * (STANDING_HEIGHT / 2.0);
                let floor = self.first_shape(place, low).unwrap_or(low);
                let feet = ABOVE.map(|above| (radius + above, place, floor + Vec3::Z * above));
                places.extend(feet);
            }
        }
        // Rather a little aside than up on something that is beside them.
        places.sort_by(|(a, ..), (b, ..)| a.total_cmp(b));
        let found = places.into_iter().find(|(_, place, feet)| {
            // Nobody gets onto a shelf that they lie under.
            (feet.z <= place.z || is_free(*place, *feet)) && self.can_stand(player, *feet)
        });
        found.map(|(.., feet)| feet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityTypes, Player};
    use physics_api::PlayerState;
    use std::time::Duration;

    const A: PlayerId = PlayerId::from_bits(1);
    const B: PlayerId = PlayerId::from_bits(2);

    /// Two players, two metres apart.
    fn world() -> World {
        let mut world = World::new(EntityTypes::default(), Duration::from_millis(10));
        let player = |id, x| Player::new(id, PlayerState::at(Vec3::X * x), Vec3::X);
        world.set_players(vec![player(A, 0.0), player(B, 2.0)]);
        world.set_falling(true);
        world
    }

    fn to(feet: Vec3) -> Arrival {
        Arrival {
            feet,
            yaw: None,
            keeps_speed: false,
        }
    }

    #[test]
    fn nobody_falls_without_a_simulation_or_with_numbers_that_make_no_sense() {
        let mut world = world();
        let nan = Vec3::X * f32::NAN;
        assert!(!world.fall(A, nan, None));
        assert!(!world.fall(A, Vec3::ZERO, Some(nan)));
        assert!(!world.fall(PlayerId::from_bits(3), Vec3::ZERO, None));
        for seconds in [-1.0, 601.0, f32::NAN] {
            assert!(!world.leave_body(A, seconds, Vec3::ZERO, None));
        }
        assert!(!world.rise(A));
        world.set_falling(false);
        assert!(!world.fall(A, Vec3::ZERO, None));
        assert!(!world.leave_body(A, 1.0, Vec3::ZERO, None));
        assert_eq!((world.falls(), world.fallen(A)), (&[][..], None));

        world.set_falling(true);
        assert!(world.fall(A, Vec3::splat(f32::MAX), None));
        let [Fall::Down { push, .. }] = world.falls() else {
            panic!("{:?}", world.falls());
        };
        assert!((push.length() - MAX_PUSH).abs() < 0.1, "{push}");
    }

    #[test]
    fn who_has_fallen_is_known_at_once_and_what_was_asked_keeps_its_order() {
        let mut world = world();
        assert!(world.fall(A, Vec3::X, None));
        let middle = Vec3::Z * STANDING_HEIGHT / 2.0;
        assert_eq!(world.fallen(A), Some(middle));
        assert!(world.fall(A, Vec3::Y, Some(Vec3::Z)));
        let b = *world.player(B).unwrap();
        assert!(world.leave_body(B, 5.0, Vec3::ZERO, None));
        assert!(world.put_player(B, to(Vec3::X * 9.0)));
        assert!(world.rise(A));
        assert_eq!(world.fallen(A), None);
        assert!(!world.rise(A));
        let down = |push, at| Fall::Down {
            player: A,
            push,
            at,
        };
        let left = Fall::Left {
            player: B,
            state: b.state,
            look: [b.yaw, b.pitch()],
            seconds: 5.0,
            push: Vec3::ZERO,
            at: None,
        };
        let all = [
            down(Vec3::X, None),
            down(Vec3::Y, Some(Vec3::Z)),
            left,
            Fall::Up { player: A },
        ];
        assert_eq!(world.falls(), all);
        world.step();
        assert_eq!(world.falls(), []);
    }

    #[test]
    fn who_has_fallen_is_in_nobodys_way_and_stands_where_they_are_put() {
        let mut world = world();
        assert!(!world.put_player(B, to(Vec3::X * 0.5)));
        world.set_fallen([(A, Vec3::Z * 0.2)].into());
        assert!(world.put_player(B, to(Vec3::X * 0.5)));
        assert!(!world.put_player(A, to(Vec3::X * 0.9)));
        assert!(world.fallen(A).is_some());
        assert!(world.put_player(A, to(Vec3::X * 5.0)));
        assert_eq!(world.fallen(A), None);
        assert_eq!(world.falls(), [Fall::Up { player: A }]);
    }

    #[test]
    fn who_gets_up_makes_room_for_others_and_who_left_is_forgotten() {
        let mut world = world();
        let here = Vec3::new(2.0, 0.0, 0.2);
        world.set_fallen([(A, here)].into());
        // Right on the other one.
        assert!(world.rise(A));
        let [a, b] = [A, B].map(|id| world.player(id).unwrap().state);
        assert!(!a.bounds().overlaps(&b.bounds()));
        let aside = (a.position - here).truncate().length();
        assert!(aside <= 1.01, "{aside}");

        world.set_fallen([(A, here)].into());
        let b = *world.player(B).unwrap();
        world.set_players(vec![b]);
        assert_eq!(world.fallen(A), None);
    }

    #[test]
    fn a_script_that_never_stops_asking_fills_no_memory() {
        let mut world = world();
        for i in 0..2000 {
            assert!(world.leave_body(A, i as f32 / 10.0, Vec3::ZERO, None));
        }
        assert_eq!(world.falls().len(), MAX_LEFT);
        let last = world.falls().last();
        assert!(matches!(last, Some(Fall::Left { seconds, .. }) if *seconds == 199.9));
        while world.fall(A, Vec3::X, None) && world.rise(A) {}
        assert!(world.falls().len() <= MAX_FALLS + 1);
        assert_eq!(world.fallen(A), None);
    }
}
