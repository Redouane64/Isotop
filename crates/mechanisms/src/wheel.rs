// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Wheels, which turn while somebody holds the use key.

use crate::turning::{Around, is_near, tell, telling, tour, turn, turned, turning};
use crate::{NOTICE, seconds_to_steps, steps};
use physics_api::{Motion, Way};
use world::{EntityId, EntityType, Error, World};

pub fn wheel() -> EntityType {
    let entity_type = EntityType::new(
        "wheel",
        "Turns while a player holds the use key, and activates others when it is fully turned",
    )
    .with_icon("rotate")
    .property(
        "angle",
        360.0,
        "How far it turns until it is fully turned. Seen against its axis, such as from \
         above, to the left, and negative angles to the right",
    )
    .unit("degrees", 45.0);
    telling(turning(entity_type, Around::Middle, 180.0), "away")
        .property(
            "wait",
            -1.0,
            "Seconds until it turns back after players let go. If negative, it stays, and \
             turns back when it is fully turned and used again",
        )
        .unit("s", 0.5)
        .property("use", true, "Players turn it with the use key")
        .state("held", false, "A player holds it")
        .state(
            "away",
            true,
            "Holding it turns it away from where it was first",
        )
        .logic(run)
        .tours(|world, id| tour(world, id, Around::Middle, world.get(id, "angle")?))
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let now = world.tick();
    let turned = turned(world, id)?;
    let angle: f64 = world.get(id, "angle")?;
    tell(world, id, angle)?;
    let wait = steps(world, id, "wait")?;

    let pressed = world.take_press(id)? && world.get(id, "use")?;
    let released = world.take_release(id)?;
    let held = (world.get(id, "held")? || pressed) && !released;
    world.set(id, "held", held)?;
    if pressed {
        let is_full = is_near(turned, angle);
        if wait.is_some() || is_near(turned, 0.0) {
            world.set(id, "away", true)?;
        } else if is_full {
            world.set(id, "away", false)?;
        }
    }

    let (to, pause) = if held {
        let away: bool = world.get(id, "away")?;
        (if away { angle } else { 0.0 }, 0)
    } else if let Some(wait) = wait {
        (0.0, wait)
    } else {
        (turned, 0)
    };
    let body = *world.body(id)?;
    let heading = match body.motion.way() {
        Way::Turn(turn) if !body.motion.has_arrived(now) => Some(f64::from(turn.to.to_degrees())),
        _ => None,
    };
    if is_near(to, turned) {
        if heading.is_some() {
            world.body_mut(id)?.motion = Motion::still(world.pose(id)?);
        }
    } else if !heading.is_some_and(|heading| is_near(heading, to)) {
        // Something in its way may need a moment to leave.
        let again = match body.blocked {
            true => seconds_to_steps(world, NOTICE),
            false => 0,
        };
        let start = now.saturating_add(pause.max(again));
        turn(world, id, Around::Middle, to, start)?;
    }
    Ok(())
}
