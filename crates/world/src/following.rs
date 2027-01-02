// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, World};
use glam::Vec3;
use paths::Path;
use physics_api::{Behind, Faces, Follow, MAX_PER_TICK, Motion, Pose, Way};
use std::collections::HashSet;

/// Places on a path that are closer are the same, in metres.
const SAME: f64 = 1e-6;
/// Longer than any train, in metres.
const FAR: f64 = 1e6;

/// That something follows another entity on its path, as a wagon follows a train or the
/// wagon before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follows {
    pub leader: EntityId,
    /// How far behind it, in metres along the path. 0 for as far as they are apart when it
    /// begins to follow.
    pub distance: f64,
    /// As in [`Follow::axles`]. `None` for that of the leader.
    pub axles: Option<f32>,
    /// `None` for that of the leader.
    pub faces: Option<Faces>,
    /// Known once the leader is on a path.
    pub(crate) spot: Option<Spot>,
    /// `None` if it stays, because its leader follows no path or itself.
    pub(crate) front: Option<Front>,
}

/// Where something is on the path of its leader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    pub path: u16,
    /// As in [`Follow::home`].
    pub home: f64,
    pub home_path: u16,
    /// How far behind the leader it stays.
    pub behind: f64,
}

/// The one that leads all others, and is no follower itself. Found out in each step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Front {
    pub entity: EntityId,
    pub behind: f64,
}

impl Follows {
    pub fn new(leader: EntityId) -> Self {
        Self {
            leader,
            distance: 0.0,
            axles: None,
            faces: None,
            spot: None,
            front: None,
        }
    }
}

impl World {
    /// The distance on a path that belongs to where the map puts the shapes of an entity,
    /// for [`Follow::home`](physics_api::Follow::home): the nearest to the middle of their
    /// lowest side, with room for both axles.
    pub fn home_on(&self, id: EntityId, path: &Path, axles: f64) -> Result<f64, Error> {
        let home = path.nearest(self.lowest(id)?);
        Ok(match path.room(axles) {
            Some((first, last)) => home.clamp(first, last),
            None => home,
        })
    }

    /// How far along a path the shapes of an entity are. On a closed path that they
    /// follow, each round counts. Of those that follow another one, where they would go on if
    /// both are the same there. Of all others, the nearest distance.
    pub fn distance_on(&self, id: EntityId, number: u16) -> Result<f64, Error> {
        let motion = self.body(id)?.motion;
        if let Way::Follow(follow) = motion.way()
            && let Some(distance) = self.distance_shared(follow, number, [])
        {
            return Ok(distance);
        }
        let place = self.pose(id)?.apply(self.lowest(id)?);
        let path = self.paths().get(number);
        Ok(path.map_or(0.0, |path| path.nearest(place)))
    }

    /// How far along another path something is that follows one, if it can change to it
    /// now: where it is and all that follow it are, both paths must be the same and lead
    /// the same way.
    pub fn shared_distance(&self, id: EntityId, number: u16) -> Option<f64> {
        let others = self.by_mover.values().filter_map(|other| {
            let (front, behind) = self.front(*other)?;
            (front == id).then_some(behind)
        });
        self.distance_shared(self.way_of(id)?, number, others)
    }

    /// Lets something that follows a path go on along another one, as fast as before, with
    /// all that follow it. Returns false if it can't change now, as
    /// [`shared_distance`](Self::shared_distance) says. The other path can end earlier, and
    /// then they brake for its end.
    pub fn switch_path(&mut self, id: EntityId, number: u16) -> Result<bool, Error> {
        let (Some(way), Some(at)) = (self.way_of(id), self.shared_distance(id, number)) else {
            return Ok(false);
        };
        if way.path == number {
            return Ok(true);
        }
        let mut way = way.switched(number, at, self.tick());
        let room = self.paths().get(number);
        if let Some((first, last)) = room.and_then(|p| self.room_on(id, p, way.axles.into())) {
            way.to = match way.goes_back() {
                true => way.to.max(first.min(at)),
                false => way.to.min(last.max(at)),
            };
        }
        self.body_mut(id)?.motion = way.into();
        Ok(true)
    }

    /// Puts the shapes of an entity where a motion begins at once, with all that follow it on
    /// its path. None of them pushes or carries anyone on the way, and each waits where
    /// someone is inside until it has room. Nobody is told that it arrived.
    pub fn jump_with(&mut self, id: EntityId, motion: Motion) -> Result<(), Error> {
        let follows = |other: &EntityId| self.front(*other).is_some_and(|(front, _)| front == id);
        let behind: Vec<EntityId> = self.by_mover.values().copied().filter(follows).collect();
        self.entity_mut(id)?.noticed.arrival = Some(motion);
        let body = self.body_mut(id)?;
        (body.motion, body.jumped) = (motion, true);
        for other in behind {
            self.body_mut(other)?.jumped = true;
        }
        Ok(())
    }

    /// The distance on a path of what follows another one now, `others` behind it.
    fn distance_shared(
        &self,
        way: Follow,
        number: u16,
        others: impl IntoIterator<Item = Behind>,
    ) -> Option<f64> {
        let here = way.distance(self.tick().saturating_sub(way.start));
        if way.path == number {
            return Some(here);
        }
        let half = f64::from(way.axles) / 2.0;
        let (mut from, mut to) = (here - half, here + half);
        for behind in others {
            let (place, half) = (here - behind.distance, f64::from(behind.axles) / 2.0);
            (from, to) = (from.min(place - half), to.max(place + half));
        }
        let paths = self.paths();
        paths
            .get(way.path)?
            .shared(paths.get(number)?, here, (from, to))
    }

    /// What its type says with [`EntityType::tours`](crate::EntityType::tours).
    pub fn tour(&self, id: EntityId) -> Result<Vec<(EntityId, Motion)>, Error> {
        match self.type_of(id)?.tour {
            Some(tour) => tour(self, id),
            None => Ok(Vec::new()),
        }
    }

    /// The middle of the lowest side of its shapes, where the map puts them.
    fn lowest(&self, id: EntityId) -> Result<Vec3, Error> {
        let bounds = self.body(id)?.bounds;
        Ok(((bounds.min + bounds.max) / 2.0).with_z(bounds.min.z))
    }

    /// Lets the shapes of an entity follow another one from the end of this step on.
    pub fn follow(&mut self, id: EntityId, follows: Follows) -> Result<(), Error> {
        let body = self.body_mut(id)?;
        let fresh = Follows {
            spot: None,
            // Until then, it is still on its way behind that one.
            front: body.follows.and_then(|before| before.front),
            ..follows
        };
        body.follows = Some(fresh);
        Ok(())
    }

    /// Lets an entity follow no other one any more. If it is on its way, it brakes.
    pub fn let_go(&mut self, id: EntityId) -> Result<(), Error> {
        let Some(follows) = self.body_mut(id)?.follows.take() else {
            return Ok(());
        };
        if let (Some(follow), Some(_)) = (self.way_of(id), follows.front) {
            let path = self.paths().get(follow.path);
            let room = path.and_then(|path| path.room(follow.axles.into()));
            self.body_mut(id)?.motion = follow.braking(self.tick(), room).into();
        }
        Ok(())
    }

    /// The one that leads an entity and all others in between, and how far in front of it
    /// that one is. `None` for an entity that follows nobody, or nobody on a path.
    pub fn front(&self, id: EntityId) -> Option<(EntityId, Behind)> {
        let front = self.body(id).ok()?.follows?.front?;
        let way = self.way_of(id)?;
        let behind = Behind {
            distance: front.behind,
            home: way.home,
            home_path: way.home_path,
            axles: way.axles,
            faces: way.faces,
        };
        Some((front.entity, behind))
    }

    /// From where to where the middle of an entity can go that touches an open path at two
    /// places, `axles` apart, so that all that follow it are on the path too. `None` for a
    /// closed path.
    pub fn room_on(&self, id: EntityId, path: &Path, axles: f64) -> Option<(f64, f64)> {
        let (mut first, mut last) = path.room(axles)?;
        for other in self.by_mover.values() {
            // One that was just changed may follow nobody any more. The next step knows.
            if let Some((front, behind)) = self.front(*other)
                && front == id
                && !self.entity(*other).is_ok_and(|entity| entity.changed)
                && let Some((from, to)) = path.room(behind.axles.into())
            {
                first = first.max(from + behind.distance);
                last = last.min(to + behind.distance);
            }
        }
        let middle = (first + last) / 2.0;
        Some((first.min(middle), last.max(middle)))
    }

    /// Someone was in the way, so the shapes of an entity stay at `pose`, where they were
    /// at `tick`. The program that runs the world says so, and then calls
    /// [`line_up`](Self::line_up).
    pub fn block(&mut self, id: EntityId, pose: Pose, tick: u32) -> Result<(), Error> {
        let motion = match self.way_of(id) {
            Some(follow) => Motion::from(follow.stopped(tick)),
            None => Motion::still(pose),
        };
        let entity = self.entity_mut(id)?;
        // It has not arrived.
        entity.noticed.arrival = Some(motion);
        let body = self.body_mut(id)?;
        (body.motion, body.blocked) = (motion, true);
        Ok(())
    }

    /// Gives all that follow others their motions: the same as that of the one in front,
    /// but further behind. So they never drift apart. Each step ends with this.
    pub fn line_up(&mut self) {
        let follows = |id: &EntityId| self.body(*id).is_ok_and(|body| body.follows.is_some());
        let followers: Vec<EntityId> = self.by_mover.values().copied().filter(follows).collect();
        if followers.is_empty() {
            return;
        }
        // Each comes after the one that it follows.
        let (mut order, mut known) = (Vec::new(), HashSet::new());
        for id in followers {
            let (mut chain, mut next) = (Vec::new(), id);
            while let Ok(body) = self.body(next)
                && let Some(follows) = body.follows
                && known.insert(next)
            {
                chain.push(next);
                next = follows.leader;
            }
            let is_circle = chain.contains(&next);
            order.extend(chain.into_iter().rev().map(|id| (id, is_circle)));
        }
        for (id, is_circle) in &order {
            let _ = match is_circle {
                true => self.stay(*id),
                false => self.align(*id),
            };
        }
        let fronts = order.iter().filter_map(|(id, _)| self.front(*id));
        let fronts: HashSet<EntityId> = fronts.map(|(front, _)| front).collect();
        let mut has_changed = false;
        for front in fronts {
            has_changed |= self.keep_on_path(front);
        }
        if has_changed {
            for (id, _) in order.iter().filter(|(_, is_circle)| !is_circle) {
                let _ = self.align(*id);
            }
        }
    }

    fn way_of(&self, id: EntityId) -> Option<Follow> {
        match self.body(id).ok()?.motion.way() {
            Way::Follow(follow) => Some(follow),
            _ => None,
        }
    }

    /// For one that follows nobody on a path, but may still do so later.
    fn stay(&mut self, id: EntityId) -> Result<(), Error> {
        let tick = self.tick();
        let way = self.way_of(id);
        let body = self.body_mut(id)?;
        let was_led = body.follows.as_mut().and_then(|f| f.front.take()).is_some();
        if let Some(way) = way.filter(|_| was_led) {
            body.motion = way.stopped(tick).into();
        }
        Ok(())
    }

    /// Puts one behind its leader, whose own motion is right already.
    fn align(&mut self, id: EntityId) -> Result<(), Error> {
        let now = self.tick();
        let Some(mut follows) = self.body(id)?.follows else {
            return Ok(());
        };
        let Ok(leader) = self.body(follows.leader) else {
            return self.let_go(id);
        };
        let front = match leader.follows {
            Some(others) => others.front,
            None => Some(Front {
                entity: follows.leader,
                behind: 0.0,
            }),
        };
        let paths = self.paths().clone();
        let (Some(front), Some(ahead)) = (front, self.way_of(follows.leader)) else {
            return self.stay(id);
        };
        let (Some(path), Some(way)) = (paths.get(ahead.path), self.way_of(front.entity)) else {
            return self.stay(id);
        };
        let axles = follows.axles.unwrap_or(ahead.axles);
        let known = follows.spot.filter(|spot| spot.path == ahead.path);
        let spot = match known {
            Some(spot) => spot,
            None => {
                // On another path, it is turned as it was on its first one.
                let first = self.way_of(id).map(|way| (way.home, way.home_path));
                let (home, home_path) = match first {
                    Some(first) => first,
                    None => (self.home_on(id, path, axles.into())?, ahead.path),
                };
                let behind = match follows.spot {
                    // On another path, all keep their distances.
                    Some(spot) => spot.behind,
                    None if follows.distance != 0.0 => follows.distance.clamp(-FAR, FAR),
                    None => {
                        let here = self.distance_on(id, ahead.path)?;
                        let there = ahead.distance(now.saturating_sub(ahead.start));
                        match path.room(axles.into()) {
                            Some((first, last)) => there - here.clamp(first, last),
                            None => (there - here).rem_euclid(path.length()),
                        }
                    }
                };
                Spot {
                    path: ahead.path,
                    home,
                    home_path,
                    behind,
                }
            }
        };
        let front = Front {
            entity: front.entity,
            behind: front.behind + spot.behind,
        };
        let motion = Motion::from(way.followed(Behind {
            distance: front.behind,
            home: spot.home,
            home_path: spot.home_path,
            axles,
            faces: follows.faces.unwrap_or(ahead.faces),
        }));
        let (here, there) = (self.pose(id)?, motion.at(now, &paths));
        (follows.spot, follows.front) = (Some(spot), Some(front));
        let body = self.body_mut(id)?;
        if known.is_none() {
            let middle = here.apply((body.bounds.min + body.bounds.max) / 2.0);
            // It must not push anyone on the way to its leader.
            body.jumped |= here.carry_by(there, middle).length() > MAX_PER_TICK;
        }
        (body.motion, body.follows) = (motion, Some(follows));
        Ok(())
    }

    /// Lets one that leads others stop before one of them would leave its path. Returns
    /// whether that changes anything.
    fn keep_on_path(&mut self, id: EntityId) -> bool {
        let Some(way) = self.way_of(id) else {
            return false;
        };
        let path = self.paths().get(way.path);
        let Some((first, last)) = path.and_then(|p| self.room_on(id, p, way.axles.into())) else {
            return false;
        };
        let to = way.to.clamp(first, last);
        if (to - way.to).abs() <= SAME {
            return false;
        }
        let now = self.tick();
        let here = way.stopped(now);
        // Never back.
        let to = match way.goes_back() {
            true => to.min(here.from),
            false => to.max(here.from),
        };
        let start = now.max(way.start);
        let motion = way.redirected(Follow { to, start, ..here }, now).into();
        let has_changed = motion != Motion::from(way);
        if let Ok(body) = self.body_mut(id) {
            body.motion = motion;
        }
        has_changed
    }
}
