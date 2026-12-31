// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{newly_touched, reach_of};
use world::{EntityId, EntityType, Error, World};

pub fn breakable() -> EntityType {
    EntityType::new(
        "breakable",
        "Breaks into pieces when something activates or shoots it",
    )
    .property("touch", false, "Players break it by touching it")
    .property("shot", true, "Weapons break it")
    .property(
        "pieces",
        "",
        "What it breaks into: wood, glass, metal or stone. As its materials say unless given",
    )
    .links("target", "What breaking it activates")
    .state("touched", false, "A player touches it")
    .needs_shapes()
    .activatable()
    .logic(run)
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let area = reach_of(world, id)?;
    let touched = newly_touched(world, id, area)? && world.get(id, "touch")?;
    let shot = world.take_shot(id)?.is_some() && world.get(id, "shot")?;
    if world.take_activation(id)? || touched || shot {
        world.activate_linked(id, "target")?;
        world.shatter(id)?;
    }
    Ok(())
}
