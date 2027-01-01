// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What can be wrong with trains, what follows them, and stops on paths, for whoever
//! makes the map.

use paths::Path;
use physics_api::{Behind, Faces};
use world::{EntityId, Error, Vec3, World};

/// What is further from its path than this, in metres, is hardly meant to be there.
const FAR: f32 = 5.0;
/// Things that are in each other by less than this, in metres, only touch.
const TOUCH: f64 = 0.01;
/// The cosine of 2 degrees. The box around something that stands askew is too large to
/// tell how long it is.
const STRAIGHT: f32 = 0.9994;

/// `None` for anything but a follower, and for one that follows nobody yet.
fn leader(world: &World, id: EntityId) -> Option<EntityId> {
    let is_follower = world.type_of(id).ok()?.name() == "follower";
    let leader = world.get(id, "leader").ok().filter(|_| is_follower);
    leader.flatten()
}

/// The one that leads all others, or the entity itself. `None` if they follow each other
/// in a circle.
fn front(world: &World, id: EntityId) -> Option<EntityId> {
    let mut front = id;
    for _ in 0..world.count() {
        match leader(world, front) {
            Some(next) => front = next,
            None => return Some(front),
        }
    }
    None
}

/// `None` without a path. One that doesn't exist is reported already.
fn path(world: &World, id: EntityId) -> Option<(&str, &Path)> {
    let front = front(world, id)?;
    // The type of a script may have no such property.
    let name = world.get(front, "path").ok()?;
    world.paths().find(name).map(|(_, path)| (name, path))
}

/// Its own, or else that of its leader.
fn axles(world: &World, id: EntityId) -> f64 {
    let own = |id| world.get(id, "axles").unwrap_or(0.0);
    let mut id = id;
    while own(id) <= 0.0
        && let Some(leader) = leader(world, id)
    {
        id = leader;
    }
    own(id)
}

/// Where something is on its path at first.
fn spot(world: &World, id: EntityId, path: &Path) -> Result<f64, Error> {
    let (mut ahead, mut id) = (0.0, id);
    while let Some(leader) = leader(world, id) {
        let distance: f64 = world.get(id, "distance")?;
        if distance == 0.0 {
            break;
        }
        ahead += distance;
        id = leader;
    }
    Ok(world.home_on(id, path, axles(world, id))? - ahead)
}

/// All that follow a train from the start, and where they are behind it. `home` is that of
/// the train.
pub(super) fn behind(
    world: &World,
    train: EntityId,
    (number, path): (u16, &Path),
    home: f64,
) -> Result<Vec<(EntityId, Behind)>, Error> {
    let mut all = Vec::new();
    for id in world.ids() {
        if id == train || front(world, id) != Some(train) || world.body(id).is_err() {
            continue;
        }
        let axles = axles(world, id);
        let distance = home - spot(world, id, path)?;
        let behind = Behind {
            distance: if path.is_closed() {
                distance.rem_euclid(path.length())
            } else {
                distance
            },
            home: world.home_on(id, path, axles)?,
            home_path: number,
            axles: axles as f32,
            faces: faces(world, id),
        };
        all.push((id, behind));
    }
    Ok(all)
}

/// Its own, or else that of its leader.
fn faces(world: &World, mut id: EntityId) -> Faces {
    loop {
        let own = world.get(id, "faces").ok().and_then(Faces::named);
        match (own, leader(world, id)) {
            (Some(faces), _) => return faces,
            (None, Some(leader)) => id = leader,
            (None, None) => return Faces::default(),
        }
    }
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
    match path(world, id) {
        Some(path) => check_near("this stop", world.get(id, "at")?, path),
        None => Ok(()),
    }
}

pub fn is_near_its_path(world: &World, id: EntityId) -> Result<(), Error> {
    let (Some(path), Ok(body)) = (path(world, id), world.body(id)) else {
        return Ok(());
    };
    let middle = (body.bounds.min + body.bounds.max) / 2.0;
    check_near(
        &format!("this {}", world.type_of(id)?.name()),
        middle.with_z(body.bounds.min.z),
        path,
    )
}

pub fn fits_its_path(world: &World, id: EntityId) -> Result<(), Error> {
    let Some((name, path)) = path(world, id) else {
        return Ok(());
    };
    let axles = axles(world, id);
    if axles >= path.length() {
        return Err(Error::Logic(format!(
            "the path {name:?} is only {:.1} m long, so a {} with {axles} m between its \
             axles has no room on it",
            path.length(),
            world.type_of(id)?.name()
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

pub fn has_a_path_to_follow(world: &World, id: EntityId) -> Result<(), Error> {
    let Some(leader) = leader(world, id) else {
        return Ok(());
    };
    let problem = |text: String| Err(Error::Logic(text));
    let Some(front) = front(world, id) else {
        return problem("it follows others in a circle, so none of them is in front".into());
    };
    let front_type = world.type_of(front)?;
    let has_path = match world.get::<&str>(front, "path") {
        Ok(path) => !path.is_empty(),
        // A script can move it along any path. The others that follow nobody are reported
        // by what they lead.
        Err(_) => front_type.script().is_some() || front_type.name() == "follower",
    };
    match has_path {
        true => Ok(()),
        false => problem(format!(
            "its leader {:?} follows no path: give the {} {:?} a `path`",
            world.name(leader)?,
            front_type.name(),
            world.name(front)?
        )),
    }
}

pub fn has_room_on_its_path(world: &World, id: EntityId) -> Result<(), Error> {
    let (Some((name, path)), Ok(_)) = (path(world, id), world.body(id)) else {
        return Ok(());
    };
    let Some(front) = front(world, id).filter(|front| world.body(*front).is_ok()) else {
        return Ok(());
    };
    let (here, length) = (spot(world, id, path)?, path.length());
    let beyond = match path.room(axles(world, id)) {
        Some((first, last)) => (first - here).max(here - last),
        // Its own front would come after it.
        None => (spot(world, front, path)? - here).abs() - length,
    };
    match beyond <= TOUCH {
        true => Ok(()),
        false => Err(Error::Logic(format!(
            "the path {name:?} is {length:.1} m long, which is {beyond:.1} m too short for this \
             follower at its place behind its leader"
        ))),
    }
}

/// The room that something takes on its path: from where to where along it, then to its
/// left, and then above it. `None` if it does not stand along it.
fn room(world: &World, id: EntityId, path: &Path) -> Result<Option<[[f64; 2]; 3]>, Error> {
    let bounds = world.body(id)?.bounds;
    let size = bounds.max - bounds.min;
    let home = path.at(world.home_on(id, path, axles(world, id))?);
    let along = home.direction.abs();
    let flat = along.truncate().normalize_or_zero();
    // The other one of the two leads to the left of the path, or to its right.
    let (length, across) = if flat.x > STRAIGHT {
        (size.x / along.x, (1, home.direction.x))
    } else if flat.y > STRAIGHT {
        (size.y / along.y, (0, -home.direction.y))
    } else {
        return Ok(None);
    };
    let (middle, half) = (spot(world, id, path)?, f64::from(length) / 2.0);
    let from_path = |axis: usize, sign: f32| {
        let ends = [bounds.min, bounds.max].map(|end| (end[axis] - home.place[axis]) * sign);
        [
            f64::from(ends[0].min(ends[1])),
            f64::from(ends[0].max(ends[1])),
        ]
    };
    let left = from_path(across.0, across.1.signum());
    Ok(Some([
        [middle - half, middle + half],
        left,
        from_path(2, 1.0),
    ]))
}

/// Looks only at those before it, so that two are reported once. One that stands on
/// another, such as a load on a wagon, or beside it, is not in it.
pub fn overlaps_no_other(world: &World, id: EntityId) -> Result<(), Error> {
    let (Some((name, path)), Ok(_)) = (path(world, id), world.body(id)) else {
        return Ok(());
    };
    let front_of_it = front(world, id);
    let Some([[from, to], left, up]) = room(world, id, path)? else {
        return Ok(());
    };
    let shared = |a: [f64; 2], b: [f64; 2]| a[1].min(b[1]) - a[0].max(b[0]);
    let is_with_it = |other: &EntityId| {
        let is_follower = leader(world, *other).is_some();
        (is_follower || Some(*other) == front_of_it)
            && world.body(*other).is_ok()
            && front(world, *other) == front_of_it
    };
    let before = world.ids().take_while(|other| *other != id);
    let after =
        front_of_it.filter(|front| world.ids().skip_while(|i| *i != id).any(|i| i == *front));
    for other in before.filter(is_with_it).chain(after) {
        let Some([[start, end], other_left, other_up]) = room(world, other, path)? else {
            continue;
        };
        if shared(left, other_left) <= TOUCH || shared(up, other_up) <= TOUCH {
            continue;
        }
        // The same place after each round.
        let round = match path.is_closed() {
            true => path.length() * ((start + end - from - to) / 2.0 / path.length()).round(),
            false => 0.0,
        };
        let shared = shared([from + round, to + round], [start, end]);
        if shared > TOUCH {
            return Err(Error::Logic(format!(
                "this follower and {:?} are in each other by {shared:.1} m along the path {name:?}",
                world.name(other)?
            )));
        }
    }
    Ok(())
}
