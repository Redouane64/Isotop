// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{newly_touched, reach_of};
use world::{EntityId, EntityType, Error, World};

pub fn breakable() -> EntityType {
    EntityType::new(
        "breakable",
        "Breaks into pieces when something activates or damages it",
    )
    .property("touch", false, "Players break it by touching it")
    .property("shot", true, "Weapons and explosions break it")
    .property("struck", true, "A blow breaks it")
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
    // Whoever hit it counts as its user.
    while world.take_strike(id)?.is_some() {}
    let blow = world.take_blow(id)?;
    let damaged = blow.is_some_and(|blow| blow.damage > 0.0)
        && world.get(id, "shot")?
        && world.get(id, "struck")?;
    if world.take_activation(id)? || touched || damaged {
        world.activate_linked(id, "target")?;
        world.shatter(id)?;
    }
    Ok(())
}
