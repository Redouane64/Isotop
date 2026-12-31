// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Clients work out the steps and other sounds in the animations of the players that they
//! know about. Those of anyone else, such as someone behind a corner, the server has to
//! tell.

use crate::sounds::REPEATED;
use animations::{Acts, AnimationSet};
use game_shared::gait::Gait;
use game_shared::protocol::{MAX_STEPS, Step};
use game_shared::{STEP_RANGE, TICKS_PER_SNAPSHOT, tick_time};
use glam::Vec3;
use std::collections::VecDeque;

/// Steps to repeat for one player at once. It is enough for a full game that runs past
/// in a crowd.
const MOST: usize = 2 * MAX_STEPS;

/// The sounds in the animations of a player on the way to the snapshot at this tick.
pub fn sounds<'a>(
    gait: &'a Gait,
    acts: &Acts,
    set: &'a AnimationSet,
    tick: u32,
) -> impl Iterator<Item = &'a str> {
    let moves = gait.animations().events().into_iter();
    // What begins right at a snapshot belongs to it, and not to the next one.
    let last = tick.saturating_sub(TICKS_PER_SNAPSHOT);
    let acts = acts.events(set, tick_time(last), tick_time(tick));
    moves.map(|(_, name)| name).chain(acts)
}

/// What one player hears of those they don't see.
#[derive(Default)]
pub struct Unseen {
    /// Lately, oldest first.
    heard: VecDeque<Step>,
    /// The players in the last snapshot, with a bit for each.
    seen: u32,
}

impl Unseen {
    /// Call it once for each snapshot that is sent. `seen` are the players in it, and
    /// `made` is what each player's animations did since the snapshot before.
    /// Returns what to tell now.
    pub fn hear<'a>(
        &mut self,
        tick: u32,
        ears: Vec3,
        seen: u32,
        made: impl Iterator<Item = &'a (u8, Step)>,
    ) -> &[Step] {
        let is_old = |step: &mut Step| tick.wrapping_sub(step.tick) >= REPEATED;
        while self.heard.pop_front_if(is_old).is_some() {}
        // To know how someone got to a place, a client also needs the one before.
        let followed = std::mem::replace(&mut self.seen, seen) & seen;
        let unseen = made.filter(|(by, _)| followed & 1 << by == 0);
        for (_, step) in unseen.filter(|(_, step)| step.place.distance(ears) < STEP_RANGE) {
            if self.heard.len() == MOST {
                self.heard.pop_front();
            }
            self.heard.push_back(step.clone());
        }
        self.heard.make_contiguous()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use animations::Act;
    use game_shared::gait::Footing;

    #[test]
    fn each_sound_belongs_to_one_snapshot() {
        let mut set = AnimationSet::default();
        let file = r#"
            [moves.walk]
            events = [{ at = 0.0, sound = "left" }, { at = 0.5, sound = "right" }]
            [actions.shoot]
            events = [{ at = 0.0, sound = "shot" }, { at = 0.05, sound = "shell" }]"#;
        set.change(file.as_bytes()).unwrap();
        let set = std::sync::Arc::new(set);
        let mut gait = Gait::new(&set, Footing::Ground, false, 0.0);
        let mut acts = Acts::default();
        let mut heard = Vec::new();
        for tick in (2..=240).step_by(2) {
            // Both begin right at a snapshot, and the second one ends the first.
            if let Some(number) = [60, 180].iter().position(|at| *at == tick) {
                let number = number as u8 + 1;
                acts.begin(Act { action: 1, number }, tick_time(tick));
            }
            let by = Vec3::X * 1.33 / 30.0;
            gait = gait.next(Footing::Ground, false, by, 0.0, tick_time(tick));
            let sounds = sounds(&gait, &acts, &set, tick);
            heard.extend(sounds.map(|name| (tick, name.to_string())));
        }
        let ticks = |sound: &str| -> Vec<u32> {
            let ticks = heard.iter().filter(|(_, name)| name == sound);
            ticks.map(|(tick, _)| *tick).collect()
        };
        assert_eq!(ticks("shot"), [60, 180]);
        assert_eq!(ticks("shell"), [64, 184]);
        // Four rounds of a second.
        assert_eq!(ticks("right").len(), 4, "{heard:?}");
        assert!((3..=4).contains(&ticks("left").len()), "{heard:?}");
    }

    /// A step of player 1 in each snapshot, for someone who sees these players in it.
    /// Returns the ticks of the steps that are told, in each.
    fn told(seen: &[u32], place: Vec3) -> Vec<Vec<u32>> {
        let mut unseen = Unseen::default();
        let snapshots = seen.iter().zip((2..).step_by(2)).map(|(seen, tick)| {
            let step = Step {
                tick,
                number: 0,
                place,
                name: "step".into(),
            };
            let told = unseen.hear(tick, Vec3::ZERO, *seen, [(1, step)].iter());
            told.iter().map(|step| step.tick).collect()
        });
        snapshots.collect()
    }

    #[test]
    fn only_steps_of_those_who_are_not_seen_are_told() {
        let near = Vec3::X * (STEP_RANGE - 0.1);
        // The first snapshot with someone doesn't say how they got there.
        assert_eq!(told(&[0b10; 3], near), [vec![2], vec![2], vec![2]]);
        let first_told = |seen: &[u32]| {
            let mut all: Vec<u32> = told(seen, near).concat();
            all.sort();
            all.dedup();
            all
        };
        assert_eq!(first_told(&[2, 2, 0, 0, 2, 2]), [2, 6, 8, 10]);
        // It doesn't matter who else is seen.
        assert_eq!(first_told(&[6, 7, 5, 1]), [2, 6, 8]);
        let far = Vec3::X * (STEP_RANGE + 0.1);
        assert_eq!(told(&[0; 2], far).concat(), [0; 0]);
    }

    #[test]
    fn steps_are_repeated_for_a_while() {
        // Not seen at first, and then all the time.
        let mut seen = [0b10; 12];
        seen[0] = 0;
        let told = told(&seen, Vec3::X);
        let count = |tick| told.iter().filter(|told| told.contains(&tick)).count();
        assert_eq!(count(2), REPEATED as usize / 2);
        assert_eq!(count(4), REPEATED as usize / 2);
        assert_eq!(count(6), 0);
    }

    #[test]
    fn a_crowd_does_not_fill_the_memory() {
        let made = |tick| {
            let step = move |number| Step {
                tick,
                number,
                place: Vec3::X,
                name: "step".into(),
            };
            (0..=u8::MAX).map(move |number| (number % 32, step(number)))
        };
        let mut unseen = Unseen::default();
        for tick in [2, 4] {
            let made: Vec<_> = made(tick).collect();
            let told = unseen.hear(tick, Vec3::ZERO, 0, made.iter());
            assert_eq!(told.len(), MOST);
            // The newest count.
            assert!(told.iter().all(|step| step.tick == tick));
        }
    }
}
