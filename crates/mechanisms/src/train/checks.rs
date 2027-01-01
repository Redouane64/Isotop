// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What can be wrong with trains and stops on paths, for whoever makes the map.

use paths::Path;
use world::{EntityId, Error, Vec3, World};

/// What is further from its path than this, in metres, is hardly meant to be there.
const FAR: f32 = 5.0;

/// `None` without a path. One that doesn't exist is reported already.
fn path(world: &World, id: EntityId) -> Result<Option<(&str, &Path)>, Error> {
    let name = world.get(id, "path")?;
    Ok(world.paths().find(name).map(|(_, path)| (name, path)))
}

fn check_near(what: &str, place: Vec3, (name, path): (&str, &Path)) -> Result<(), Error> {
    let away = path.at(path.nearest(place)).place.distance(place);
    match away <= FAR {
        true => Ok(()),
        false => Err(Error::Logic(format!(
            "{what} is {away:.1} m away from the path {name:?}"
        ))),
    }
}

pub fn is_near_the_path(world: &World, id: EntityId) -> Result<(), Error> {
    match path(world, id)? {
        Some(path) => check_near("this stop", world.get(id, "at")?, path),
        None => Ok(()),
    }
}

pub fn is_near_its_path(world: &World, id: EntityId) -> Result<(), Error> {
    let (Some(path), Ok(body)) = (path(world, id)?, world.body(id)) else {
        return Ok(());
    };
    let middle = (body.bounds.min + body.bounds.max) / 2.0;
    check_near("this train", middle.with_z(body.bounds.min.z), path)
}

pub fn fits_its_path(world: &World, id: EntityId) -> Result<(), Error> {
    let Some((name, path)) = path(world, id)? else {
        return Ok(());
    };
    let axles: f64 = world.get(id, "axles")?;
    if axles >= path.length() {
        return Err(Error::Logic(format!(
            "the path {name:?} is only {:.1} m long, so a train with {axles} m between its \
             axles has no room on it",
            path.length()
        )));
    }
    let bends = path.parts().iter().filter_map(|part| part.bend);
    match bends.min_by(|a, b| a.radius.total_cmp(&b.radius)) {
        Some(bend) if bend.radius < axles => Err(Error::Logic(format!(
            "the bend at point {} of the path {name:?} has a radius of {:.2} m, which is too \
             tight for {axles} m between the axles: make the radius at least as large, or `axles` \
             smaller",
            bend.point + 1,
            bend.radius
        ))),
        _ => Ok(()),
    }
}
