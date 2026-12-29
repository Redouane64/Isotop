// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{newly_touched, reach_of};
use world::{EntityId, EntityType, Error, World};

pub fn breakable() -> EntityType {
    EntityType::new("breakable", "Disappears when something activates it")
        .property("touch", false, "Players break it by touching it")
        .links("target", "What breaking it activates")
        .state("touched", false, "A player touches it")
        .needs_shapes()
        .activatable()
        .logic(run)
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let area = reach_of(world, id)?;
    let touched = newly_touched(world, id, area)? && world.get(id, "touch")?;
    if world.take_activation(id)? || touched {
        world.activate_linked(id, "target")?;
        world.remove(id)?;
    }
    Ok(())
}
