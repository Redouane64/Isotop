// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Wind, conveyors and currents of the map that go on and off, or get stronger and weaker.

use world::{EntityId, EntityType, Error, Strength, World};

pub fn flow() -> EntityType {
    let entity_type = EntityType::new(
        "flow",
        "Switches the forces and the water of the map that name it, such as wind, a conveyor or \
         a river. Activating it turns them on or off",
    )
    .with_icon("zap");
    settling(entity_type, 0.0)
        .property("on", true, "Whether they move things")
        .property(
            "strength",
            1.0,
            "How strong they are while it is on, compared with what the map says. Less than 0 \
             goes the other way",
        )
        .unit("times", 0.1)
        .range(-1.0, 1.0)
        .activatable()
        .logic(|world, id| {
            let mut on: bool = world.get(id, "on")?;
            if world.take_activation(id)? {
                on = !on;
                world.set(id, "on", on)?;
            }
            let strength = match on {
                true => world.get::<f64>(id, "strength")? as f32,
                false => 0.0,
            };
            settle(world, id, strength)
        })
}

/// Adds the properties that [`settle`] needs.
pub fn settling(entity_type: EntityType, seconds: f64) -> EntityType {
    entity_type
        .property(
            "settle",
            seconds,
            "How long the forces and the water that it switches take to change",
        )
        .unit("s", 0.5)
        .range(0.0, Strength::MAX_TIME)
        .state("settled", false, "They have had a strength before")
}

/// Changes how strong what an entity switches is. Call this at every step. At first it
/// happens at once.
pub fn settle(world: &mut World, id: EntityId, strength: f32) -> Result<(), Error> {
    if !world.get(id, "settled")? {
        world.set(id, "settled", true)?;
        let strength = Strength::steady(strength).map_err(Error::Logic)?;
        return world.set_strength(id, strength);
    }
    let seconds = world.get(id, "settle")?;
    world.change_strength(id, strength, seconds)
}
