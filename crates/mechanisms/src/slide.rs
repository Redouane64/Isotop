// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Doors and lifts: shapes that go to another place, wait there and return.

use crate::{newly_touched, reach_of, steps};
use physics_api::Motion;
use world::{EntityId, EntityType, Error, Vec3, World};

/// A lift starts this many seconds after it is called. By then even distant
/// players know about it, and see it start smoothly.
const NOTICE: f64 = 0.25;

pub fn door() -> EntityType {
    slider(
        EntityType::new(
            "door",
            "Opens when something activates it, and closes again",
        ),
        Vec3::new(0.0, 0.0, 2.5),
        0.0,
    )
}

pub fn lift() -> EntityType {
    slider(
        EntityType::new(
            "lift",
            "Carries players to another place when something calls it, and returns",
        ),
        Vec3::new(0.0, 0.0, 3.0),
        NOTICE,
    )
}

fn slider(entity_type: EntityType, way: Vec3, notice: f64) -> EntityType {
    entity_type
        .property("move", way, "How far it goes, in metres")
        .property("speed", 2.0, "Metres per second")
        .property(
            "wait",
            3.0,
            "Seconds until it returns. If negative, it stays until it is activated again",
        )
        .property("touch", false, "Players start it by touching it")
        .state("away", false, "It is to go to the other place, or to stay")
        .state("touched", false, "A player touches it")
        .needs_shapes()
        .activatable()
        .logic(move |world, id| run(world, id, notice))
}

fn run(world: &mut World, id: EntityId, notice: f64) -> Result<(), Error> {
    let now = world.tick();
    let area = reach_of(world, id)?;
    let touched = newly_touched(world, id, area)? && world.get(id, "touch")?;
    let activated = world.take_activation(id)? || touched;
    let away: bool = world.get(id, "away")?;
    let wait = steps(world, id, "wait")?;
    let body = *world.body(id)?;
    let still = body.motion.has_arrived(now);
    // Its way back has been set, but it has not left yet.
    let waits = !still && !body.motion.has_started(now);
    let soon = now.saturating_add((notice / world.step_length().as_secs_f64()) as u32);

    let (goes_away, start) = if body.blocked {
        (!away, now)
    } else if let Some(wait) = wait
        && ((away && still) || (!away && waits && activated))
    {
        (false, now.saturating_add(wait))
    } else if activated && !away {
        (true, if still { soon } else { now })
    } else if activated && still {
        (false, soon)
    } else {
        return Ok(());
    };
    let to = if goes_away {
        world.get(id, "move")?
    } else {
        Vec3::ZERO
    };
    let speed: f64 = world.get(id, "speed")?;
    let per_step = (speed * world.step_length().as_secs_f64()) as f32;
    let here = Motion::still(body.motion.at(now));
    world.body_mut(id)?.motion = here.towards(start, to, per_step);
    world.set(id, "away", goes_away)
}
