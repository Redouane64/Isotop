// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{newly_touched, reach_of};
use world::{EntityId, EntityType, Error, World};

pub fn breakable() -> EntityType {
    EntityType::new(
        "breakable",
        "Breaks into pieces when something activates or damages it",
    )
    .with_icon("hammer")
    .property("touch", false, "Players break it by touching it")
    .property("shot", true, "Weapons and explosions break it")
    .property("pieces", "", "What it breaks into, and how that sounds")
    .choices(&[
        ("", "As its materials say, and stone for models"),
        ("wood", "Boards and splinters"),
        ("glass", "Shards"),
        ("metal", "Sheets of metal"),
        ("stone", "Lumps of stone"),
    ])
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
    while world.take_shot(id)?.is_some() {}
    let blow = world.take_blow(id)?;
    let damaged = blow.is_some_and(|blow| blow.damage > 0.0) && world.get(id, "shot")?;
    if world.take_activation(id)? || touched || damaged {
        world.activate_linked(id, "target")?;
        world.shatter(id)?;
    }
    Ok(())
}
