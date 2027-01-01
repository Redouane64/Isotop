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
use std::collections::{BTreeMap, VecDeque};

/// Steps to remember for one player at once. It is enough for a full game that runs past
/// in a crowd.
const MOST: usize = 4 * MAX_STEPS;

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

/// What one player hears of those they don't see, or perhaps don't see yet.
///
/// To know how someone got to a place, a client needs a snapshot with them before, and any of
/// those can be lost. So only the steps of whoever was in sight all the time since a snapshot
/// that arrived are left out. Of the others, a client may know some, and then it can tell
/// by [`Step::by`].
#[derive(Default)]
pub struct Unseen {
    /// Of everyone, lately, oldest first, with who it was.
    heard: VecDeque<(u8, Step)>,
    /// Those in the last snapshot, by their numbers.
    followed: BTreeMap<u8, Followed>,
}

/// Someone who has been in every snapshot for a while.
struct Followed {
    /// The tick of the first one.
    since: u32,
    /// The tick of the first one that is known to have arrived.
    arrived: Option<u32>,
}

impl Unseen {
    /// Call it once for each snapshot that is sent. `seen` are the players in it, with a bit
    /// for each, `arrived` is the tick of the last one that is known to have arrived, and
    /// `made` is what each player's animations did since the snapshot before.
    /// Returns what to tell now.
    pub fn hear<'a>(
        &mut self,
        tick: u32,
        ears: Vec3,
        seen: u32,
        arrived: Option<u32>,
        made: impl Iterator<Item = &'a (u8, Step)>,
    ) -> Vec<Step> {
        let is_old = |(_, step): &mut (u8, Step)| tick.wrapping_sub(step.tick) >= REPEATED;
        while self.heard.pop_front_if(is_old).is_some() {}
        let is_seen = |by: u8| seen & 1 << by != 0;
        // Those on the way between two snapshots that arrived.
        self.heard.retain(|(by, step)| {
            let followed = self.followed.get(by).and_then(|followed| followed.arrived);
            let has_heard = followed.is_some_and(|first| first < step.tick)
                && arrived.is_some_and(|last| last >= step.tick);
            step.by.is_none() || !has_heard
        });
        self.followed.retain(|by, _| is_seen(*by));
        for by in (0..u32::BITS as u8).filter(|by| is_seen(*by)) {
            let followed = self.followed.entry(by).or_insert(Followed {
                since: tick,
                arrived: None,
            });
            let arrived = arrived.filter(|arrived| *arrived >= followed.since);
            followed.arrived = followed.arrived.or(arrived);
        }
        for (by, step) in made.filter(|(_, step)| step.place.distance(ears) < STEP_RANGE) {
            if self.heard.len() == MOST {
                self.heard.pop_front();
            }
            let step = Step {
                by: is_seen(*by).then_some(*by),
                ..step.clone()
            };
            self.heard.push_back((*by, step));
        }
        let is_known = |(by, step): &&(u8, Step)| {
            let followed = self.followed.get(by).and_then(|followed| followed.arrived);
            step.by.is_some() && followed.is_some_and(|arrived| arrived < step.tick)
        };
        let told = self.heard.iter().filter(|heard| !is_known(heard));
        told.map(|(_, step)| step.clone()).collect()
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

    /// A step of player 1 in each snapshot, for someone who sees these players in it, and
    /// hears of it `late` snapshots later, if it is not lost. Returns the steps that are told,
    /// in each.
    fn told(seen: &[u32], late: usize, lost: &[usize], place: Vec3) -> Vec<Vec<Step>> {
        let mut unseen = Unseen::default();
        let tick = |i: usize| 2 * i as u32 + 2;
        let snapshots = seen.iter().enumerate().map(|(i, seen)| {
            let step = Step {
                tick: tick(i),
                number: 0,
                by: None,
                place,
                name: "step".into(),
            };
            let arrived = (0..(i + 1).saturating_sub(late)).rev();
            let arrived = arrived.filter(|i| !lost.contains(i)).map(tick).next();
            let made = [(1, step)];
            unseen.hear(tick(i), Vec3::ZERO, *seen, arrived, made.iter())
        });
        snapshots.collect()
    }

    /// The ticks of those steps, each once, and whether they say who it was.
    fn first_told(told: Vec<Vec<Step>>) -> Vec<(u32, bool)> {
        let all = told.concat().into_iter();
        let mut all: Vec<_> = all.map(|step| (step.tick, step.by.is_some())).collect();
        all.sort();
        all.dedup();
        all
    }

    #[test]
    fn only_steps_of_those_who_are_not_surely_seen_are_told() {
        let near = Vec3::X * (STEP_RANGE - 0.1);
        let first = |seen: &[u32], late, lost: &[usize]| first_told(told(seen, late, lost, near));
        // The first snapshot with someone doesn't say how they got there.
        assert_eq!(first(&[0b10; 9], 1, &[]), [(2, true)]);
        // For the first three, nobody knows yet whether it arrived.
        let first_three = [(2, true), (4, true), (6, true)];
        assert_eq!(first(&[0b10; 9], 3, &[]), first_three);
        // The first one is lost.
        assert_eq!(first(&[0b10; 9], 1, &[0]), [(2, true), (4, true)]);
        // It doesn't matter who else is seen.
        let (out, back) = ([(6, false), (8, false)], (10, true));
        let expected = [&[(2, true)][..], &out, &[back]].concat();
        assert_eq!(first(&[2, 2, 0, 0, 2, 2], 1, &[]), expected);
        let others = first(&[6, 7, 5, 1], 1, &[]);
        assert_eq!(others, [(2, true), (6, false), (8, false)]);
        // Someone goes out of sight, perhaps before the last snapshot with them arrived.
        let seen = [2, 2, 2, 2, 2, 0];
        assert!(told(&seen, 1, &[4], near)[5].iter().any(|s| s.tick == 10));
        let far = Vec3::X * (STEP_RANGE + 0.1);
        assert!(told(&[0; 2], 1, &[], far).concat().is_empty());
    }

    #[test]
    fn steps_are_repeated_for_a_while() {
        // Not seen at first, and then all the time.
        let mut seen = [0b10; 12];
        seen[0] = 0;
        let told = told(&seen, 1, &[], Vec3::X);
        let count = |tick| {
            let all = told.iter().flatten();
            all.filter(|step| step.tick == tick).count()
        };
        assert_eq!(count(2), REPEATED as usize / 2);
        assert_eq!(count(4), REPEATED as usize / 2);
        assert_eq!(count(8), 0);
    }

    #[test]
    fn a_crowd_does_not_fill_the_memory() {
        let made = |tick| {
            let step = move |number| Step {
                tick,
                number,
                by: None,
                place: Vec3::X,
                name: "step".into(),
            };
            (0..=u8::MAX).map(move |number| (number % 32, step(number)))
        };
        let mut unseen = Unseen::default();
        for tick in [2, 4] {
            let made: Vec<_> = made(tick).collect();
            let told = unseen.hear(tick, Vec3::ZERO, 0, None, made.iter());
            assert_eq!(told.len(), MOST);
            // The newest count.
            assert!(told.iter().all(|step| step.tick == tick));
        }
    }
}
