// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Doors, lifts and everything else in the map that moves.
//!
//! The own player is shown where the server will have it once the newest command
//! arrives there. Movers are shown at that same moment, or a player on a lift
//! would sink into it. That is possible because a [`Motion`] also says where a
//! mover will be. Only its changes come as a surprise, and the view glides over
//! those.

use crate::glide::Glide;
use game_shared::TICK_SECONDS;
use game_shared::protocol::Snapshot;
use glam::Vec3;
use physics_api::{Motion, Physics, PlayerState};
use std::collections::VecDeque;

/// Snapshots to look back on, about a second.
const MAX_LEADS: usize = 32;

pub struct Movers {
    list: Vec<Mover>,
    /// The server's earliest tick that can run the next command.
    tick: u32,
    /// How far the server's ticks were ahead of the numbers of the commands they
    /// ran, in the last snapshots.
    leads: VecDeque<i64>,
    /// The movers that players carry, and by whom. They are in nobody's way.
    carried: Vec<(usize, u8)>,
    /// The buttons pressed lately, and at which of the server's ticks.
    presses: Vec<(usize, u32)>,
    /// The tick of the first snapshot. What broke before is old news.
    joined: Option<u32>,
    /// What broke since `take_breaks` was called last.
    breaks: Vec<Break>,
}

/// Another player, as last heard.
pub struct Neighbor {
    /// On the ground only if something carries them, because just that is known.
    pub state: PlayerState,
    /// The mover that carries them.
    pub riding: Option<usize>,
}

/// Something in the map that has just broken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Break {
    /// Position in `Map::movers`.
    pub mover: usize,
    /// How far it was from where the map puts it.
    pub place: Vec3,
}

#[derive(Clone, Copy, Default)]
struct Mover {
    motion: Motion,
    place: Vec3,
    view: Glide,
    /// The tick at which it broke last.
    broke: u32,
    /// It was put somewhere else since `correct_view` was called last.
    jumped: bool,
}

impl Movers {
    pub fn new(count: usize) -> Self {
        Self {
            list: vec![Mover::default(); count],
            tick: 0,
            leads: VecDeque::new(),
            carried: Vec::new(),
            presses: Vec::new(),
            joined: None,
            breaks: Vec::new(),
        }
    }

    /// Goes back to the moment of a snapshot, and learns what it says.
    pub fn apply(&mut self, physics: &mut dyn Physics, snapshot: &Snapshot) {
        let (tick, command) = (snapshot.tick, snapshot.command);
        let presses = snapshot.presses.iter();
        let presses = presses.map(|(i, ago)| (usize::from(*i), tick.saturating_sub((*ago).into())));
        self.presses = presses.collect();
        let joined = *self.joined.get_or_insert(tick);
        for (index, motion) in &snapshot.motions {
            let index = usize::from(*index);
            let Some(mover) = self.list.get_mut(index) else {
                continue;
            };
            mover.jumped |= is_jump(mover.motion, *motion);
            mover.motion = *motion;
            if let Some((place, broke)) = motion.broke()
                && broke > joined.max(mover.broke)
            {
                mover.broke = broke;
                self.breaks.push(Break {
                    mover: index,
                    place,
                });
            }
        }
        let carried = snapshot.carried.iter();
        let carried = carried
            .map(|(mover, by)| (usize::from(*mover), *by))
            .collect();
        for (dropped, _) in std::mem::replace(&mut self.carried, carried) {
            // It was shown elsewhere.
            if let Some(mover) = self.list.get_mut(dropped) {
                mover.jumped = true;
            }
        }
        // The snapshot has all commands up to its own tick.
        self.tick = tick.saturating_add(1);
        for (i, mover) in self.list.iter_mut().enumerate() {
            mover.place = mover.motion.at(tick);
            let is_carried = self.carried.iter().any(|(carried, _)| *carried == i);
            let gone = Motion::gone().end();
            physics.place_mover(i, if is_carried { gone } else { mover.place });
        }
        if command > 0 {
            if self.leads.len() == MAX_LEADS {
                self.leads.pop_front();
            }
            self.leads.push_back(i64::from(tick) - i64::from(command));
        }
    }

    /// After a wait, in which the ticks went on but not the numbers of commands.
    pub fn forget_leads(&mut self) {
        self.leads.clear();
    }

    /// Lets time pass until the server runs this command, and takes the player
    /// and the others along.
    pub fn advance(
        &mut self,
        physics: &mut dyn Physics,
        command: u32,
        player: &mut PlayerState,
        others: &mut [Neighbor],
    ) {
        // The lead only grows for a moment when packets come late: the server
        // then runs several commands in one tick.
        let lead = self.leads.iter().min();
        let tick = lead.and_then(|lead| u32::try_from(lead + i64::from(command)).ok());
        self.tick = tick.unwrap_or(0).max(self.tick);
        for (i, mover) in self.list.iter_mut().enumerate() {
            let to = mover.motion.at(self.tick);
            if self.carried.iter().any(|(carried, _)| *carried == i) {
                mover.place = to;
                continue;
            }
            // A mover that this player blocks waits for the server's decision.
            if to != mover.place {
                let riders = others.iter_mut().filter(|other| other.riding == Some(i));
                let mut players = vec![&mut *player];
                players.extend(riders.map(|other| &mut other.state));
                if physics.move_mover(i, to, &mut players) {
                    mover.place = to;
                }
            }
            let before = match to == mover.place {
                true => mover.motion.at(self.tick.saturating_sub(1)),
                false => mover.place,
            };
            physics.set_before(i, before, TICK_SECONDS);
        }
    }

    /// After a tick.
    pub fn advance_view(&mut self) {
        for mover in &mut self.list {
            mover.view.advance(mover.place);
        }
    }

    /// Where every mover is, as distances from where the map puts them.
    pub fn places(&self) -> Vec<Vec3> {
        self.list.iter().map(|mover| mover.place).collect()
    }

    /// Shows them where they are, for the first time.
    pub fn show(&mut self) {
        for mover in &mut self.list {
            mover.view = Glide::new(mover.place);
        }
    }

    /// Lets the view glide from these places to the corrected ones, unless something
    /// jumped there.
    pub fn correct_view(&mut self, before: &[Vec3]) {
        for (mover, before) in self.list.iter_mut().zip(before) {
            if std::mem::take(&mut mover.jumped) {
                mover.view = Glide::new(mover.place);
            } else {
                mover.view.correct(*before, mover.place);
            }
        }
    }

    pub fn place(&self, mover: usize) -> Option<Vec3> {
        self.list.get(mover).map(|mover| mover.place)
    }

    pub fn motions(&self) -> impl Iterator<Item = Motion> {
        self.list.iter().map(|mover| mover.motion)
    }

    /// Returns everything that breaks exactly once, however often the server
    /// repeats it.
    pub fn take_breaks(&mut self) -> Vec<Break> {
        std::mem::take(&mut self.breaks)
    }

    /// The server's tick at which movers are shown now.
    pub fn tick(&self) -> u32 {
        self.tick
    }

    /// What players carry, by position in `Map::movers`, and who. `view` doesn't know
    /// where it is.
    pub fn carried(&self) -> &[(usize, u8)] {
        &self.carried
    }

    pub fn presses(&self) -> &[(usize, u32)] {
        &self.presses
    }

    pub fn view(&self, left: f32) -> Vec<Vec3> {
        let views = self.list.iter().map(|mover| mover.view.at(left));
        views.collect()
    }
}

/// In metres.
const NEAR: f32 = 0.5;

/// Whether a mover was put somewhere at once. What only stopped early, because
/// someone was in the way, is still on its line.
fn is_jump(before: Motion, after: Motion) -> bool {
    let (from, to) = (before.path().map(|(from, ..)| from), before.end());
    let (from, place) = (from.unwrap_or(to), after.end());
    let way = to - from;
    let share = (place - from).dot(way) / way.length_squared().max(f32::MIN_POSITIVE);
    let nearest = from + way * share.clamp(0.0, 1.0);
    // Nobody is put somewhere so near. It is something loose that was not where this
    // client expected it.
    after.path().is_none() && place.distance(nearest) > NEAR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_leaves_its_line_jumps() {
        let still = Motion::still(Vec3::X);
        let away = still.towards(50, Vec3::X * 3.0, 0.1);
        let two = Motion::still(Vec3::X * 2.0);
        assert!(is_jump(still, two) && is_jump(still, Motion::gone()));
        assert!(is_jump(away, Motion::still(Vec3::ZERO)));
        assert!(is_jump(away, Motion::still(Vec3::X * 4.0)));
        for after in [two, still, Motion::still(Vec3::X * 3.0), away] {
            assert!(!is_jump(away, after), "{after:?}");
        }
        assert!(!is_jump(still, away) && !is_jump(still, still));
    }
}
