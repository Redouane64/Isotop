// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The paths of the map, and things that follow them.

use crate::functions::{Host, List, Results, steps, text, unexpected};
use paths::Path;
use physics_api::{Faces, Follow, Motion, Way};
use script_api::{Kind, Parameter, Value};
use world::EntityId;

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
        "path_closed",
        "Tells whether a path of the map is closed: its end leads on to its start, so what \
         follows it can go round and round.",
        vec![path()],
        vec![input("closed", Kind::Bool, "False for one with two ends")],
        |host, inputs| match inputs {
            [Value::Text(name)] => {
                let (_, path) = find(host.world.paths(), name)?;
                Ok(vec![Value::Bool(path.is_closed())])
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
        "path_speed",
        "Tells how fast the shapes of an entity go along the path that they follow now, also \
         while they speed up or brake.",
        vec![input("entity", Kind::Entity, "One with shapes")],
        vec![input(
            "speed",
            Kind::Number,
            "In metres per second. Negative on the way to the start of the path, and 0 if they \
             stand or follow no path",
        )],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                let motion = host.world.body(*id).map_err(text)?.motion;
                let Way::Follow(follow) = motion.way() else {
                    return Ok(vec![Value::Number(0.0)]);
                };
                let passed = host.world.tick().saturating_sub(follow.start);
                let per_step = f64::from(follow.speed_at(passed));
                let speed = per_step / host.world.step_length().as_secs_f64();
                let signed = if follow.goes_back() { -speed } else { speed };
                Ok(vec![Value::Number(signed)])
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
         anew. They stop if something is in the way. Without a distance they go to the end of \
         the path, or to its start with a negative speed. On a closed path they then go round \
         and round, until another call says where to stop.",
        vec![
            input("entity", Kind::Entity, "One with shapes"),
            path(),
            input(
                "speed",
                Kind::Number,
                "The fastest they get, in metres per second. Without a distance, a negative one \
                 leads back to the start of the path",
            ),
            input(
                "distance",
                Kind::Number,
                "Where they stop, in metres from the start of the path, as `path_distance` tells \
                 it. Unless given, the end of the path that the speed leads to, or never on a \
                 closed one",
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
    list.while_running(
        "put_on_path",
        "Puts the shapes of an entity on a path at once, this far from its start, where they \
         stand still. All that follow them come along, as far behind as before. Nobody is \
         carried there or pushed: whoever rides stays where they are, and shapes wait to appear \
         where a player is inside them. `arrived` is not called.",
        vec![
            input("entity", Kind::Entity, "One with shapes"),
            path(),
            input(
                "distance",
                Kind::Number,
                "In metres from the start of the path, as `path_distance` tells it. On an open \
                 path, the nearest one where all of them have room",
            ),
            input("faces", Kind::Text, "As for `follow_path`").optional(),
            input("axles", Kind::Number, "As for `follow_path`").optional(),
        ],
        vec![],
        put,
    );
}

fn facing(faces: &Value) -> Result<Faces, String> {
    match faces {
        Value::Text(name) => Faces::named(name)
            .ok_or_else(|| "`faces` must be one of `nowhere`, `sides`, `everywhere`".to_string()),
        _ => Ok(Faces::Everywhere),
    }
}

fn number(value: &Value, default: f64) -> f64 {
    match value {
        Value::Number(number) => *number,
        _ => default,
    }
}

/// The distance on a path that belongs to where the map puts an entity, and the number of
/// that path: on every path, it is turned as it was on its first one.
fn home(
    host: &Host,
    id: EntityId,
    (number, path): (u16, &Path),
    axles: f64,
) -> Result<(f64, u16), String> {
    match host.world.body(id).map_err(text)?.motion.way() {
        Way::Follow(old) if old.home_path != number => Ok((old.home, old.home_path)),
        _ => Ok((host.world.home_on(id, path, axles).map_err(text)?, number)),
    }
}

fn put(host: &mut Host, inputs: &[Value]) -> Results {
    let [
        Value::Entity(id),
        Value::Text(name),
        Value::Number(distance),
        faces,
        axles,
    ] = inputs
    else {
        return unexpected();
    };
    let (faces, axles) = (facing(faces)?, number(axles, 0.0).max(0.0));
    let paths = host.world.paths().clone();
    let (path, on) = find(&paths, name)?;
    let (home, home_path) = home(host, *id, (path, on), axles)?;
    let room = host.world.room_on(*id, on, axles);
    let at = room.map_or(*distance, |(low, high)| distance.clamp(low, high));
    let stands = Follow {
        path,
        home,
        home_path,
        from: at,
        to: at,
        start: host.world.tick(),
        enter: 0.0,
        speed: 0.0,
        gain: 0.0,
        axles: axles as f32,
        faces,
    };
    host.world.jump_with(*id, stands.into()).map_err(text)?;
    Ok(vec![])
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
    let faces = facing(faces)?;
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
    let end = match *speed < 0.0 {
        true => f64::NEG_INFINITY,
        false => f64::INFINITY,
    };
    let (from, to) = (limited(from), limited(number(distance, end)));
    let per_step = host.world.step_length().as_secs_f64();
    let (home, home_path) = home(host, *id, (path, on), axles)?;
    let fresh = Follow {
        path,
        home,
        home_path,
        from,
        to,
        start: now.saturating_add(delay),
        enter: 0.0,
        speed: (speed.abs() * per_step) as f32,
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
