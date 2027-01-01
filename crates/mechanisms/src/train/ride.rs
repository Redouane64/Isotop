// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Trains on a path. All distances are along it. On a closed path they go on and on,
//! also below 0.

use super::checks;
use crate::{NOTICE, seconds_to_steps, steps};
use paths::Path;
use physics_api::{Faces, Follow, Motion, Way};
use std::iter;
use world::{EntityId, Error, World};

/// Places on a path that are closer are the same, in metres.
const SAME: f64 = 1e-3;
/// The same place on two paths that are the same there can be this far apart, in metres.
const NEAR: f64 = 0.02;
/// Of a stop, if its path doesn't exist.
const NOWHERE: f64 = -1.0;

/// The logic of a stop: finds out where on its path it is.
pub fn measure(world: &mut World, id: EntityId) -> Result<(), Error> {
    if !(world.take_start(id)? | world.take_change(id)?) {
        return Ok(());
    }
    let found = world.paths().find(world.get(id, "path")?);
    let distance = match found {
        Some((_, path)) => path.nearest(world.get(id, "at")?),
        None => NOWHERE,
    };
    world.set(id, "distance", distance)
}

/// Where a train is on its path, and which way it goes.
struct Place<'a> {
    path: &'a Path,
    /// Where it can go, unless the path is closed.
    room: Option<(f64, f64)>,
    at: f64,
    /// 1 towards the end of the path, and -1 towards its start.
    way: f64,
}

impl Place<'_> {
    /// How far it is to a place ahead. `None` if it never gets there.
    fn to(&self, place: f64) -> Option<f64> {
        if let Some((first, last)) = self.room {
            let ahead = (place.clamp(first, last) - self.at) * self.way;
            return (ahead > SAME).then_some(ahead);
        }
        let round = self.path.length();
        let ahead = ((place - self.at) * self.way).rem_euclid(round);
        Some(if ahead > SAME { ahead } else { ahead + round })
    }

    /// Whether it has passed a place since it was this far behind.
    fn has_passed(&self, place: f64, gone: f64) -> bool {
        let behind = match self.room {
            Some((first, last)) => (self.at - place.clamp(first, last)) * self.way,
            None => {
                let behind = (self.at - place) * self.way;
                (behind + SAME).rem_euclid(self.path.length()) - SAME
            }
        };
        (-SAME..=gone + SAME).contains(&behind)
    }

    /// How far it is to the end of an open path, and infinitely far on a closed one.
    fn to_end(&self) -> f64 {
        self.room.map_or(f64::INFINITY, |(first, last)| {
            let end = if self.way > 0.0 { last } else { first };
            ((end - self.at) * self.way).max(0.0)
        })
    }
}

/// The stops on a path, with the distance of each.
fn stops(world: &mut World, path: &str) -> Result<Vec<(EntityId, f64)>, Error> {
    let mut stops = Vec::new();
    for stop in world.find_type("stop")? {
        let distance = world.get(stop, "distance")?;
        if distance != NOWHERE && world.get::<&str>(stop, "path")? == path {
            stops.push((stop, distance));
        }
    }
    Ok(stops)
}

pub fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let now = world.tick();
    let wanted: String = world.get(id, "path")?;
    let mut name: String = world.get(id, "rides")?;
    let paths = world.paths().clone();
    let Ok(mut body) = world.body(id).copied() else {
        return Ok(());
    };
    let is_on = |path: u16| matches!(body.motion.way(), Way::Follow(way) if way.path == path);
    let rides = paths.find(&name).filter(|(path, _)| is_on(*path));
    if rides.is_none()
        && wanted != name
        && let Some((number, _)) = paths.find(&wanted)
    {
        // Its first path, or a script has moved it away from the one before.
        name.clone_from(&wanted);
        let here = world.distance_on(id, number)?;
        world.set(id, "rides", name.as_str())?;
        world.set(id, "place", here)?;
        world.set(id, "next", here)?;
    }
    let Some((mut number, mut path)) = paths.find(&name) else {
        return Ok(());
    };
    let axles: f64 = world.get(id, "axles")?;
    if !world.get(id, "begun")? {
        let home = world.home_on(id, path, axles)?;
        world.set(id, "begun", true)?;
        world.set(id, "place", home)?;
        // Those that follow it see from this where it is.
        let rest = Follow {
            from: home,
            to: home,
            ..settings(world, id, number, axles)?
        };
        world.body_mut(id)?.motion = rest.into();
        // By the next step, all stops know where they are.
        return match world.get(id, "runs")? {
            true => world.activate(id),
            false => Ok(()),
        };
    }

    let mut follow = match body.motion.way() {
        Way::Follow(follow) if follow.path == number => Some(follow),
        _ => None,
    };
    let passed = |follow: &Follow| now.saturating_sub(follow.start);
    let mut place = Place {
        path,
        room: world.room_on(id, path, axles),
        at: match follow {
            Some(follow) => follow.distance(passed(&follow)),
            None => world.get(id, "place")?,
        },
        way: if world.get(id, "back")? { -1.0 } else { 1.0 },
    };
    let mut going: bool = world.get(id, "going")?;
    let mut travelling: bool = world.get(id, "travelling")?;
    let has_started = body.motion.has_started(now);
    let has_arrived = follow.is_some() && !body.blocked && body.motion.has_arrived(now);

    // By then even distant players know that it starts, and see it do so smoothly.
    let notice = seconds_to_steps(world, NOTICE);
    let mut pause = notice;
    let next: f64 = world.get(id, "next")?;
    let beyond = (place.at - next) * place.way;
    // The last bit takes a few steps.
    let is_there = match follow {
        Some(follow) if !body.blocked && (follow.to - next).abs() <= SAME => has_arrived,
        _ => beyond >= -SAME,
    };
    let mut all = None;
    if travelling && is_there {
        let stops = all.insert(stops(world, &name)?);
        for (stop, _) in stops.iter().filter(|(_, at)| place.has_passed(*at, beyond)) {
            match steps(world, *stop, "wait")? {
                Some(wait) => pause = pause.max(wait),
                None if has_arrived => going = false,
                None => {}
            }
            world.activate_linked(*stop, "target")?;
        }
        let next = next_stop(&place, stops);
        world.set(id, "next", next)?;
    }
    if travelling && has_arrived {
        travelling = false;
        let is_end = place.to_end() <= SAME;
        going &= !is_end || world.get::<&str>(id, "ends")? == "return";
    }
    let toggled = world.take_activation(id)?;
    going ^= toggled;

    let switches = match paths.find(&wanted) {
        // Until all of it is where both are the same, it goes on along the old one.
        Some((to, other)) if to != number && follow.is_some() && world.switch_path(id, to)? => {
            (number, path) = (to, other);
            true
        }
        _ => false,
    };
    if switches {
        world.set(id, "rides", wanted.as_str())?;
        name = wanted;
        body = *world.body(id)?;
        if let Way::Follow(way) = body.motion.way() {
            follow = Some(way);
            // It still waits as long as the stop said.
            pause = pause.max(way.start.saturating_sub(now));
            place.at = way.distance(passed(&way));
        }
        place.path = path;
        place.room = world.room_on(id, path, axles);
        all = None;
    }
    world.set(id, "place", place.at)?;
    if travelling && !body.blocked && !toggled && !switches {
        return Ok(());
    }
    if let Some(follow) = follow.filter(|_| travelling && !has_started && !going) {
        // It had not left yet.
        world.body_mut(id)?.motion = follow.stopped(now).into();
        travelling = false;
    } else if travelling || going {
        let stops = match all {
            Some(stops) => stops,
            None => stops(world, &name)?,
        };
        let follow = follow.filter(|_| travelling && has_started && !body.blocked);
        if follow.is_none() && place.to_end() <= SAME {
            place.way = -place.way;
        }
        let settings = settings(world, id, number, axles)?;
        let gain = f64::from(settings.gain);
        // The shortest way to stop gently, if it only begins once distant players know.
        let shortest = follow.map_or(0.0, |follow| {
            let notice = if switches { 0 } else { notice };
            let soon = passed(&follow).saturating_add(notice);
            let speed = f64::from(follow.speed_at(soon));
            (follow.distance(soon) - place.at).abs() + speed * speed / 2.0 / gain.max(1e-9)
        });
        // It may have heard of a stop too late to brake gently, unless it does so already.
        let skips = |ahead: f64| match follow {
            Some(follow) if switches => {
                let planned = (follow.to - place.at).abs();
                ahead < shortest - NEAR && (ahead - planned).abs() > NEAR
            }
            _ => !going && ahead < shortest - SAME,
        };
        let way = way_to_stop(world, &place, &stops, going, shortest, skips)?;
        let fresh = Follow {
            from: place.at,
            to: place.at + way * place.way,
            start: now.saturating_add(pause),
            ..settings
        };
        let motion = follow.map_or(fresh, |old| old.redirected(fresh, now));
        travelling = way > SAME;
        going &= travelling;
        if travelling {
            world.body_mut(id)?.motion = motion.into();
        }
        let next = next_stop(&place, &stops);
        world.set(id, "next", next)?;
    }
    world.set(id, "back", place.way < 0.0)?;
    world.set(id, "going", going)?;
    world.set(id, "travelling", travelling)
}

/// What the properties of a train say. It still goes nowhere.
fn settings(world: &World, id: EntityId, path: u16, axles: f64) -> Result<Follow, Error> {
    let (home, home_path) = match world.body(id)?.motion.way() {
        // On every path, it is turned as it was on its first one.
        Way::Follow(way) => (way.home, way.home_path),
        _ => match world.paths().get(path) {
            Some(on) => (world.home_on(id, on, axles)?, path),
            None => (0.0, path),
        },
    };
    let per_step = world.step_length().as_secs_f64();
    let (speed, gain): (f64, f64) = (world.get(id, "speed")?, world.get(id, "gain")?);
    Ok(Follow {
        path,
        home,
        home_path,
        from: 0.0,
        to: 0.0,
        start: world.tick(),
        enter: 0.0,
        speed: (speed * per_step) as f32,
        gain: (gain * per_step * per_step) as f32,
        axles: axles as f32,
        faces: Faces::named(world.get(id, "faces")?).unwrap_or_default(),
    })
}

/// From one end of its path to the other, or once around a closed one. Without a path it
/// goes nowhere, because that depends on its stops.
pub fn tour(world: &World, id: EntityId) -> Result<Vec<(EntityId, Motion)>, Error> {
    let Some((number, path)) = world.paths().find(world.get(id, "path")?) else {
        return Ok(Vec::new());
    };
    let axles = world.get(id, "axles")?;
    let home = world.home_on(id, path, axles)?;
    let (mut first, mut last) = path.room(axles).unwrap_or((home, home + path.length()));
    let behind = checks::behind(world, id, (number, path), home)?;
    for (_, behind) in &behind {
        if let Some((from, to)) = path.room(behind.axles.into()) {
            first = first.max(from + behind.distance);
            last = last.min(to + behind.distance);
        }
    }
    let follow = Follow {
        from: first,
        to: last.max(first),
        ..settings(world, id, number, axles)?
    };
    let others = behind
        .into_iter()
        .map(|(other, behind)| (other, follow.followed(behind).into()));
    Ok(iter::once((id, follow.into())).chain(others).collect())
}

/// Where the next stop is, or where no train ever gets.
fn next_stop(place: &Place, stops: &[(EntityId, f64)]) -> f64 {
    let ahead = stops.iter().filter_map(|(_, at)| place.to(*at));
    let nearest = ahead.min_by(f64::total_cmp);
    nearest.map_or(f64::MAX * place.way, |ahead| place.at + ahead * place.way)
}

/// How far a train goes until it stops: where it has to wait, or if it is no longer
/// `going`, at any stop. It passes those that it `skips`, and brakes within `shortest` if
/// there are none.
fn way_to_stop(
    world: &World,
    place: &Place,
    stops: &[(EntityId, f64)],
    going: bool,
    shortest: f64,
    skips: impl Fn(f64) -> bool,
) -> Result<f64, Error> {
    let mut nearest = place.to_end();
    for (stop, at) in stops {
        let Some(mut ahead) = place.to(*at) else {
            continue;
        };
        if going && steps(world, *stop, "wait")? == Some(0) {
            continue;
        }
        if skips(ahead) {
            // Only at its next visit.
            match place.room {
                None => ahead += place.path.length(),
                Some(_) => continue,
            }
        }
        nearest = nearest.min(ahead);
    }
    Ok(match stops.is_empty() && !going {
        true => nearest.min(shortest),
        false => nearest,
    })
}
