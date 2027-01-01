// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Doors and lifts: shapes that go to another place, wait there and return.

use crate::{NEVER, NOTICE, newly_touched, reach_of, seconds_to_steps, steps};
use physics_api::{Motion, Pose};
use world::{EntityId, EntityType, Error, Meaning, Vec3, World};

pub fn door() -> EntityType {
    slider(
        EntityType::new(
            "door",
            "Opens when something activates it, and closes again",
        )
        .with_icon("door"),
        Vec3::new(0.0, 0.0, 2.5),
        0.0,
    )
}

pub fn lift() -> EntityType {
    slider(
        EntityType::new(
            "lift",
            "Carries players to another place when something calls it, and returns",
        )
        .with_icon("lift"),
        Vec3::new(0.0, 0.0, 3.0),
        NOTICE,
    )
}

/// The state of what can be held at its other place.
pub const HELD: &str = "held_until";
pub const HELD_DOC: &str = "The last step for which something holds it at the other place";

/// Keeps something at its other place, or sends it there, until the next step. Returns whether
/// it can be held, which is so if it uses [`next_way`].
pub fn hold(world: &mut World, id: EntityId) -> Result<bool, Error> {
    let properties = world.type_of(id)?.properties();
    let can_be_held = properties.iter().any(|property| property.name == HELD);
    if can_be_held {
        // Its logic may have run already in this step.
        world.set(id, HELD, f64::from(world.tick()) + 1.0)?;
    }
    Ok(can_be_held)
}

fn slider(entity_type: EntityType, way: Vec3, notice: f64) -> EntityType {
    entity_type
        .property("move", way, "How far it goes, and which way")
        .unit("m", 0.25)
        .means(Meaning::Way)
        .property("speed", 2.0, "How fast it goes")
        .unit("m/s", 0.5)
        .range(0.0, 36.0)
        .property(
            "wait",
            3.0,
            "Seconds until it returns. If negative, it stays until it is activated again",
        )
        .unit("s", 0.5)
        .property(
            "starts_away",
            false,
            "It is at the other place at first, and returns there",
        )
        .property("touch", false, "Players start it by touching it")
        .property("use", false, "Players start it with the use key")
        .state("begun", false, "It has been put at the other place")
        .state(
            "away",
            false,
            "It is to leave where it was at first, or to stay away",
        )
        .state("touched", false, "A player touches it")
        .state(HELD, NEVER, HELD_DOC)
        .needs_shapes()
        .activatable()
        .logic(move |world, id| run(world, id, notice))
        .tours(|world, id| {
            let (to, speed) = (world.get(id, "move")?, per_step(world, id)?);
            Ok(vec![(id, Motion::line(Pose::HOME, to, 0, speed))])
        })
}

fn run(world: &mut World, id: EntityId, notice: f64) -> Result<(), Error> {
    let (mut home, mut other) = (Vec3::ZERO, world.get(id, "move")?);
    if world.get(id, "starts_away")? {
        (home, other) = (other, home);
        if !world.get(id, "begun")? {
            world.body_mut(id)?.jump(home);
            return world.set(id, "begun", true);
        }
    }
    let Some((goes_away, start)) = next_way(world, id, notice)? else {
        return Ok(());
    };
    let to = if goes_away { other } else { home };
    let motion = Motion::line(world.pose(id)?, to, start, per_step(world, id)?);
    world.body_mut(id)?.motion = motion;
    Ok(())
}

fn per_step(world: &World, id: EntityId) -> Result<f32, Error> {
    let speed: f64 = world.get(id, "speed")?;
    Ok((speed * world.step_length().as_secs_f64()) as f32)
}

/// Whether something that goes to another place and returns sets off now: whether it goes
/// away, and at which tick. It needs the properties `wait`, `touch` and `use`, and the
/// states `away`, `touched` and `held_until`.
pub fn next_way(
    world: &mut World,
    id: EntityId,
    notice: f64,
) -> Result<Option<(bool, u32)>, Error> {
    let now = world.tick();
    let area = reach_of(world, id)?;
    let touched = newly_touched(world, id, area)? && world.get(id, "touch")?;
    let used = world.take_press(id)? && world.get(id, "use")?;
    let away: bool = world.get(id, "away")?;
    let held = world.get::<f64>(id, HELD)? >= f64::from(now);
    let activated = world.take_activation(id)? || touched || used || held;
    let wait = steps(world, id, "wait")?;
    let body = *world.body(id)?;
    let still = body.motion.has_arrived(now);
    // Its way back has been set, but it has not left yet.
    let waits = !still && !body.motion.has_started(now);
    let soon = now.saturating_add(seconds_to_steps(world, notice));

    let (goes_away, start) = if body.blocked {
        (!away, now)
    } else if held && away {
        return Ok(None);
    } else if let Some(wait) = wait
        && ((away && still) || (!away && waits && activated && !held))
    {
        (false, now.saturating_add(wait))
    } else if activated && !away {
        (true, if still { soon } else { now })
    } else if activated && still {
        (false, soon)
    } else {
        return Ok(None);
    };
    world.set(id, "away", goes_away)?;
    Ok(Some((goes_away, start)))
}
