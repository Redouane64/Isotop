// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Machines that turn on and on, such as fans.

use crate::flow::{settle, settling};
use crate::turning::{Around, tour, turn, turned, turning};
use crate::{NOTICE, seconds_to_steps};
use physics_api::Motion;
use world::{EntityId, EntityType, Error, World};

pub fn rotor() -> EntityType {
    let entity_type = EntityType::new(
        "rotor",
        "Turns on and on, such as a fan. Activating it stops it or starts it again, with the wind \
         that it switches",
    )
    .with_icon("rotate");
    let entity_type = settling(entity_type, 1.0);
    turning(entity_type, Around::Middle, 90.0)
        .property("on", true, "Whether it turns at first")
        .state("begun", false, "Its logic has run before")
        .state("turning", false, "It turns, or will soon")
        .activatable()
        .logic(run)
        .tours(|world, id| tour(world, id, Around::Middle, 360.0))
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let now = world.tick();
    turned(world, id)?;
    let mut turning: bool = world.get(id, "turning")?;
    if !world.get(id, "begun")? {
        world.set(id, "begun", true)?;
        turning = world.get(id, "on")?;
    }
    turning ^= world.take_activation(id)?;
    world.set(id, "turning", turning)?;
    settle(world, id, f32::from(u8::from(turning)))?;
    let stands = world.body(id)?.motion.has_arrived(now);
    if turning && stands {
        // Also after something in its way stopped it.
        let start = now.saturating_add(seconds_to_steps(world, NOTICE));
        turn(world, id, Around::Middle, f64::INFINITY, start)?;
    } else if !turning && !stands {
        world.body_mut(id)?.motion = Motion::still(world.pose(id)?);
    }
    Ok(())
}
