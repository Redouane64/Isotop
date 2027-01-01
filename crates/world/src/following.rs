// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, World};
use paths::Path;

impl World {
    /// The distance on a path that belongs to where the map puts the shapes of an entity,
    /// for [`Follow::home`](physics_api::Follow::home): the nearest to the middle of their
    /// lowest side, with room for both axles.
    pub fn home_on(&self, id: EntityId, path: &Path, axles: f64) -> Result<f64, Error> {
        let bounds = self.body(id)?.bounds;
        let middle = (bounds.min + bounds.max) / 2.0;
        let home = path.nearest(middle.with_z(bounds.min.z));
        Ok(match path.room(axles) {
            Some((first, last)) => home.clamp(first, last),
            None => home,
        })
    }
}
