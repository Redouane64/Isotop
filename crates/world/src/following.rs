// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, World};
use glam::Vec3;
use paths::Path;
use physics_api::{Motion, Way};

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
    /// follow, each round counts. Of those that don't follow it, the nearest distance.
    pub fn distance_on(&self, id: EntityId, number: u16) -> Result<f64, Error> {
        let motion = self.body(id)?.motion;
        if let Way::Follow(follow) = motion.way()
            && follow.path == number
        {
            return Ok(follow.distance(self.tick().saturating_sub(follow.start)));
        }
        let place = self.pose(id)?.apply(self.lowest(id)?);
        let path = self.paths().get(number);
        Ok(path.map_or(0.0, |path| path.nearest(place)))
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
}
