// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The paths of the map, and things that follow them.

use crate::functions::{Host, List, Results, steps, text, unexpected};
use paths::Path;
use physics_api::{Faces, Follow, Motion, Way};
use script_api::{Kind, Parameter, Value};

/// Metres per second that something on a path gains in a second.
const GAIN: f64 = 1.0;
/// Further than this, in metres, nothing moves in a step.
const FAR: f32 = 1.0;

fn find<'a>(paths: &'a paths::Paths, name: &str) -> Result<(u16, &'a Path), String> {
    let found = paths.find(name);
    found.ok_or_else(|| format!("the map has no path {name:?}"))
}

pub fn define(list: &mut List) {
    let input = Parameter::new;
    let path = || input("path", Kind::Text, "The name of a path of the map");
    list.while_running(
        "path_length",
        "Tells how long a path of the map is.",
        vec![path()],
        vec![input("length", Kind::Number, "In metres")],
        |host, inputs| match inputs {
            [Value::Text(name)] => {
                let (_, path) = find(host.world.paths(), name)?;
                Ok(vec![Value::Number(path.length())])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "path_place",
        "Tells which place on a path is this far from its start, and where the path leads there. \
         An open path stops at its ends, and a closed one goes on and on.",
        vec![path(), input("distance", Kind::Number, "In metres")],
        vec![
            input("place", Kind::Vector, "In the map"),
            input("direction", Kind::Vector, "With a length of 1"),
        ],
        |host, inputs| match inputs {
            [Value::Text(name), Value::Number(distance)] => {
                let spot = find(host.world.paths(), name)?.1.at(*distance);
                Ok(vec![
                    Value::Vector(spot.place),
                    Value::Vector(spot.direction),
                ])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "path_nearest",
        "Tells how far from its start a path is nearest to a place.",
        vec![path(), input("place", Kind::Vector, "In the map")],
        vec![input("distance", Kind::Number, "In metres")],
        |host, inputs| match inputs {
            [Value::Text(name), Value::Vector(place)] => {
                let (_, path) = find(host.world.paths(), name)?;
                Ok(vec![Value::Number(path.nearest(*place))])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "path_distance",
        "Tells how far along a path the shapes of an entity are. Each round counts while they \
         follow a closed one. If they don't follow it, this is the nearest distance to them.",
        vec![input("entity", Kind::Entity, "One with shapes"), path()],
        vec![input("distance", Kind::Number, "In metres")],
        |host, inputs| match inputs {
            [Value::Entity(id), Value::Text(name)] => {
                let (number, _) = find(host.world.paths(), name)?;
                let distance = host.world.distance_on(*id, number).map_err(text)?;
                Ok(vec![Value::Number(distance)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "path_shared",
        "Tells how far along another path the shapes of an entity are, if `follow_path` can lead \
         them on along it now without a jerk. That is so if both paths are the same, and lead \
         the same way, everywhere between the first and the last of them and of all that follow \
         them. So a train with wagons can take another track before the two part.",
        vec![
            input("entity", Kind::Entity, "One that follows a path"),
            path(),
        ],
        vec![
            input(
                "distance",
                Kind::Number,
                "In metres. Nothing if they can't change now",
            )
            .optional(),
        ],
        |host, inputs| match inputs {
            [Value::Entity(id), Value::Text(name)] => {
                let (number, _) = find(host.world.paths(), name)?;
                let distance = host.world.shared_distance(*id, number);
                Ok(vec![distance.map_or(Value::Nothing, Value::Number)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "follow_path",
        "Moves the shapes of an entity along a path, as a `train` goes. They speed up, and slow \
         down in time. From anywhere else they get to the nearest place on the path at once, so \
         the map should put them on it, looking where it leads. The middle of their lowest side \
         follows the path. Call it again for another distance or speed on the way: nothing \
         jerks, unless they have to turn back. With another path, they go on along that just as \
         smoothly if `path_shared` tells a distance, and otherwise get there at once and start \
         anew. They stop if something is in the way.",
        vec![
            input("entity", Kind::Entity, "One with shapes"),
            path(),
            input(
                "speed",
                Kind::Number,
                "The fastest they get, in metres per second",
            ),
            input(
                "distance",
                Kind::Number,
                "Where they stop, in metres from the start of the path, as `path_distance` tells \
                 it. Unless given, the end of the path, or never on a closed one",
            )
            .optional(),
            input(
                "gain",
                Kind::Number,
                "How much faster or slower they get, in metres per second each second. 1 unless \
                 given",
            )
            .optional(),
            input(
                "delay",
                Kind::Number,
                "Seconds until they start, if they stand still. With 0.25, distant players see \
                 even the start smoothly",
            )
            .optional(),
            input(
                "faces",
                Kind::Text,
                "How they turn with the path: `nowhere`, `sides`, or `everywhere`, which is also \
                 uphill and downhill and what they do unless given",
            )
            .optional(),
            input(
                "axles",
                Kind::Number,
                "How far apart the two places are that stay on the path, in metres. Only the \
                 middle unless given",
            )
            .optional(),
        ],
        vec![],
        follow,
    );
}

fn follow(host: &mut Host, inputs: &[Value]) -> Results {
    let [
        Value::Entity(id),
        Value::Text(name),
        Value::Number(speed),
        distance,
        gain,
        delay,
        faces,
        axles,
    ] = inputs
    else {
        return unexpected();
    };
    let faces = match faces {
        Value::Text(name) => {
            Faces::named(name).ok_or("`faces` must be one of `nowhere`, `sides`, `everywhere`")?
        }
        _ => Faces::Everywhere,
    };
    let number = |value: &Value, default| match value {
        Value::Number(number) => *number,
        _ => default,
    };
    let (gain, axles) = (number(gain, GAIN), number(axles, 0.0).max(0.0));
    let delay = steps(&host.world, number(delay, 0.0))? as u32;
    let paths = host.world.paths().clone();
    let (path, on) = find(&paths, name)?;
    let now = host.world.tick();
    // On a path that is the same here, they just go on.
    host.world.switch_path(*id, path).map_err(text)?;
    let body = *host.world.body(*id).map_err(text)?;
    let from = host.world.distance_on(*id, path).map_err(text)?;
    let room = host.world.room_on(*id, on, axles);
    let limited = |distance: f64| room.map_or(distance, |(low, high)| distance.clamp(low, high));
    let (from, to) = (limited(from), limited(number(distance, f64::INFINITY)));
    let per_step = host.world.step_length().as_secs_f64();
    let (home, home_path) = match body.motion.way() {
        // On every path, they are turned as they were on their first one.
        Way::Follow(old) if old.home_path != path => (old.home, old.home_path),
        _ => (host.world.home_on(*id, on, axles).map_err(text)?, path),
    };
    let fresh = Follow {
        path,
        home,
        home_path,
        from,
        to,
        start: now.saturating_add(delay),
        enter: 0.0,
        speed: (speed * per_step) as f32,
        gain: (gain * per_step * per_step) as f32,
        axles: axles as f32,
        faces,
    };
    let old = match body.motion.way() {
        Way::Follow(old) if old.path == path => Some(old),
        _ => None,
    };
    let goes_on = |old: &Follow| {
        // One that was changed in this step has not started again, but goes on.
        let has_started = body.motion.has_started(now) || old.enter > 0.0;
        let is_moving = has_started && !body.motion.has_arrived(now);
        is_moving && (old.to > from) == (to > from)
    };
    let motion = match old.filter(goes_on) {
        Some(old) => old.redirected(fresh, now),
        None => fresh,
    };
    let motion = Motion::from(motion);
    let (here, there) = (host.world.pose(*id).map_err(text)?, motion.at(now, &paths));
    let middle = (body.bounds.min + body.bounds.max) / 2.0;
    let body = host.world.body_mut(*id).map_err(text)?;
    body.motion = motion;
    // It must not push anyone on the way to its path.
    body.jumped |= here.carry_by(there, here.apply(middle)).length() > FAR;
    Ok(vec![])
}
