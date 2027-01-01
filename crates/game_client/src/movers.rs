// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Doors, lifts and everything else in the map that moves.
//!
//! The own player is shown where the server will have it once the newest command
//! arrives there. Movers are shown at that same moment, or a player on a lift
//! would sink into it. That is possible because a [`Motion`] also says where a
//! mover will be. Only its changes come as a surprise, and the view glides over
//! those.

use crate::glide::GlidingPose;
use crate::neighbors::Neighbor;
use game_shared::TICK_SECONDS;
use game_shared::protocol::{Course, Snapshot};
use paths::Paths;
use physics_api::{Behind, Motion, Physics, PlayerState, Pose, Way};
use std::collections::VecDeque;
use world::Strength;

/// Snapshots to look back on, about a second.
const MAX_LEADS: usize = 32;

pub struct Movers {
    list: Vec<Mover>,
    /// Each that leads others, and those behind it, by their places in `list`. The first
    /// one of each is the one that goes first. All others are alone.
    trains: Vec<Vec<usize>>,
    /// Those of the map.
    paths: Paths,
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
    /// How strong the forces and currents are that something switches, and the tick of the
    /// packet that said so.
    strengths: (u32, Vec<Strength>),
}

/// Something in the map that has just broken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Break {
    /// Position in `Map::movers`.
    pub mover: usize,
    /// Where it was.
    pub pose: Pose,
}

#[derive(Clone, Copy, Default)]
struct Mover {
    motion: Motion,
    /// The place in the list of the one that it follows, and how.
    behind: Option<(usize, Behind)>,
    pose: Pose,
    view: GlidingPose,
    /// The tick at which it broke last.
    broke: u32,
    /// It was put somewhere else since `correct_view` was called last.
    jumped: bool,
    /// Someone had no room, so it stays here until the server says how it goes on.
    /// Going after the motion later, it could leap over a player.
    waits: bool,
}

impl Movers {
    pub fn new(count: usize, paths: Paths) -> Self {
        Self {
            list: vec![Mover::default(); count],
            trains: (0..count).map(|i| vec![i]).collect(),
            paths,
            tick: 0,
            leads: VecDeque::new(),
            carried: Vec::new(),
            presses: Vec::new(),
            joined: None,
            breaks: Vec::new(),
            strengths: Default::default(),
        }
    }

    /// They count from the next call of `apply` or `advance`.
    pub fn hear_strengths(&mut self, tick: u32, strengths: Vec<Strength>) {
        if tick >= self.strengths.0 {
            self.strengths = (tick, strengths);
        }
    }

    /// How strong the forces and currents are now, by position in `Map::flows`.
    pub fn strengths(&self) -> Vec<f32> {
        let (_, strengths) = &self.strengths;
        strengths.iter().map(|s| s.at(self.tick)).collect()
    }

    /// Goes back to the moment of a snapshot, and learns what it says.
    pub fn apply(&mut self, physics: &mut dyn Physics, snapshot: &Snapshot) {
        let (tick, command) = (snapshot.tick, snapshot.command);
        let presses = snapshot.presses.iter();
        let presses = presses.map(|(i, ago)| (usize::from(*i), tick.saturating_sub((*ago).into())));
        self.presses = presses.collect();
        let joined = *self.joined.get_or_insert(tick);
        for (index, course) in &snapshot.motions {
            let index = usize::from(*index);
            let Some(mover) = self.list.get_mut(index) else {
                continue;
            };
            let motion = match *course {
                Course::Own(motion) => motion,
                Course::Behind { leader, behind } => {
                    mover.behind = Some((leader.into(), behind));
                    continue;
                }
            };
            mover.behind = None;
            mover.jumped |= is_jump(mover.motion, motion, &self.paths);
            mover.motion = motion;
            if let Some((pose, broke)) = motion.broke()
                && broke > joined.max(mover.broke)
            {
                mover.broke = broke;
                self.breaks.push(Break { mover: index, pose });
            }
        }
        if !snapshot.motions.is_empty() {
            self.line_up();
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
            mover.pose = mover.motion.at(tick, &self.paths);
            mover.waits = false;
            let is_carried = self.carried.iter().any(|(carried, _)| *carried == i);
            physics.place_mover(i, if is_carried { Pose::GONE } else { mover.pose });
        }
        physics.set_strengths(&self.strengths());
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
        physics.set_strengths(&self.strengths());
        for train in &self.trains {
            let mut moves = Vec::new();
            for &i in train {
                let mover = &mut self.list[i];
                let to = mover.motion.at(self.tick, &self.paths);
                if self.carried.iter().any(|(carried, _)| *carried == i) {
                    mover.pose = to;
                } else if to != mover.pose && !mover.waits {
                    moves.push((i, to));
                }
            }
            if !moves.is_empty() {
                let is_moving = |mover| moves.iter().any(|(i, _)| *i == mover);
                let riders = others
                    .iter_mut()
                    .filter(|other| other.riding.is_some_and(is_moving));
                let mut players = vec![&mut *player];
                players.extend(riders.map(|other| &mut other.state));
                if physics.move_movers(&moves, &mut players) {
                    for (i, to) in moves {
                        self.list[i].pose = to;
                    }
                } else {
                    for (i, _) in moves {
                        self.list[i].waits = true;
                    }
                }
            }
        }
        for (i, mover) in self.list.iter().enumerate() {
            if self.carried.iter().any(|(carried, _)| *carried == i) {
                continue;
            }
            let before = match mover.waits {
                true => mover.pose,
                false => mover.motion.at(self.tick.saturating_sub(1), &self.paths),
            };
            physics.set_before(i, before, TICK_SECONDS);
        }
    }

    /// Gives all that follow others the motions of these. One whose leader has none on a path
    /// keeps what it had: the server soon says more.
    fn line_up(&mut self) {
        let mut trains = vec![Vec::new(); self.list.len()];
        for i in 0..self.list.len() {
            let mover = self.list[i];
            let (leader, place) = match mover.behind {
                Some((leader, behind))
                    if let Some(front) = self.list.get(leader)
                        && front.behind.is_none()
                        && let Way::Follow(way) = front.motion.way() =>
                {
                    self.list[i].motion = way.followed(behind).into();
                    let back = way.goes_back();
                    (
                        leader,
                        if back {
                            -behind.distance
                        } else {
                            behind.distance
                        },
                    )
                }
                _ => (i, 0.0),
            };
            trains[leader].push((place, i));
        }
        let in_order = |mut train: Vec<(f64, usize)>| {
            train.sort_by(|a, b| a.0.total_cmp(&b.0));
            train.into_iter().map(|(_, i)| i).collect()
        };
        trains.retain(|train| !train.is_empty());
        self.trains = trains.into_iter().map(in_order).collect();
    }

    /// After a tick.
    pub fn advance_view(&mut self) {
        for mover in &mut self.list {
            mover.view.advance(mover.pose);
        }
    }

    /// Where every mover is.
    pub fn poses(&self) -> Vec<Pose> {
        self.list.iter().map(|mover| mover.pose).collect()
    }

    /// Shows them where they are, without a glide.
    pub fn show(&mut self) {
        for mover in &mut self.list {
            mover.view = GlidingPose::new(mover.pose);
        }
    }

    /// Lets the view glide from these places to the corrected ones, unless something
    /// jumped there. Returns whether the `floor` of the player is shown there at once.
    pub fn correct_view(&mut self, before: &[Pose], floor: Option<usize>) -> bool {
        let mut at_once = false;
        for (i, (mover, before)) in self.list.iter_mut().zip(before).enumerate() {
            let is_there = if std::mem::take(&mut mover.jumped) {
                mover.view = GlidingPose::new(mover.pose);
                true
            } else {
                mover.view.correct(*before, mover.pose)
            };
            at_once |= is_there && floor == Some(i);
        }
        at_once
    }

    pub fn pose(&self, mover: usize) -> Option<Pose> {
        self.list.get(mover).map(|mover| mover.pose)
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

    pub fn view(&self, left: f32) -> Vec<Pose> {
        let views = self.list.iter().map(|mover| mover.view.at(left));
        views.collect()
    }
}

/// In metres, and in radians.
const NEAR: f32 = 0.5;

/// Whether a mover was put somewhere at once. What only stopped early, because
/// someone was in the way, is still on its way.
fn is_jump(before: Motion, after: Motion, paths: &Paths) -> bool {
    let Way::Still(pose) = after.way() else {
        return false;
    };
    let nearest = before.nearest(pose, paths);
    let pose = pose.around(nearest.pivot());
    // Nobody is put somewhere so near. It is something loose that was not where this
    // client expected it.
    pose.place().distance(nearest.place()) > NEAR
        || pose.turn().angle_between(nearest.turn()) > NEAR
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use paths::{Path, Point};
    use physics_api::{Faces, Follow, Turn};
    use std::f32::consts::{FRAC_PI_2, PI};

    #[test]
    fn only_what_leaves_its_line_jumps() {
        let still = Motion::still(Vec3::X);
        let away = Motion::line(Vec3::X.into(), Vec3::X * 3.0, 50, 0.1);
        let two = Motion::still(Vec3::X * 2.0);
        let is_jump = |before, after| is_jump(before, after, &Paths::default());
        assert!(is_jump(still, two) && is_jump(still, Motion::gone()));
        assert!(is_jump(away, Motion::still(Vec3::ZERO)));
        assert!(is_jump(away, Motion::still(Vec3::X * 4.0)));
        for after in [two, still, Motion::still(Vec3::X * 3.0), away] {
            assert!(!is_jump(away, after), "{after:?}");
        }
        assert!(!is_jump(still, away) && !is_jump(still, still));
    }

    #[test]
    fn what_was_stopped_on_a_turn_or_a_path_does_not_jump() {
        let corners = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0)];
        let points = corners.map(|(x, y)| Point {
            place: Vec3::new(x, y, 0.0),
            radius: Some(8.0),
        });
        let paths = [Path::new(&points, false).unwrap()].into_iter().collect();
        let door = |to| {
            let turn = Turn {
                base: Pose::HOME.around(Vec3::Y),
                axis: Vec3::Z,
                from: 0.0,
                to,
                start: 50,
                speed: 0.02,
            };
            Motion::turning(turn).unwrap()
        };
        let train = |to| {
            Motion::from(Follow {
                path: 0,
                home: 2.0,
                home_path: 0,
                from: 2.0,
                to,
                start: 50,
                enter: 0.0,
                speed: 0.1,
                gain: 0.01,
                axles: 1.0,
                faces: Faces::Sides,
            })
        };
        let ways = [(door(FRAC_PI_2), door(PI)), (train(20.0), train(30.0))];
        for (motion, further) in ways {
            for tick in (50..400).step_by(20) {
                let stopped = Motion::still(motion.at(tick, &paths));
                assert!(!is_jump(motion, stopped, &paths), "{motion:?} at {tick}");
            }
            let beyond = Motion::still(further.end(&paths));
            assert!(is_jump(motion, beyond, &paths), "{motion:?}");
            assert!(is_jump(motion, Motion::gone(), &paths));
            let aside = motion.at(100, &paths).moved(Vec3::Z);
            assert!(is_jump(motion, Motion::still(aside), &paths));
            assert!(!is_jump(motion, further, &paths));
        }
    }
}
