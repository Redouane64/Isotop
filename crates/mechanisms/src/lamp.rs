// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lights of the map that go on and off.

use world::{EntityType, Error, Shine};

pub fn lamp() -> EntityType {
    EntityType::new(
        "lamp",
        "Switches the lights of the map that name it. Activating it turns them on or off",
    )
    .with_icon("light")
    .property("on", true, "Whether it shines")
    .property(
        "pattern",
        "z",
        "How bright it is while it is on, again and again: letters from `a` (dark) to `z` (as \
         bright as the map says), ten for each second. `zzzazzaz` flickers",
    )
    .activatable()
    .logic(|world, id| {
        let mut on: bool = world.get(id, "on")?;
        if world.take_activation(id)? {
            on = !on;
            world.set(id, "on", on)?;
        }
        let wanted = match on {
            true => Shine::new(&world.get::<String>(id, "pattern")?).map_err(Error::Logic)?,
            false => Shine::dark(),
        };
        match wanted == world.shine(id) {
            true => Ok(()),
            false => world.set_shine(id, wanted),
        }
    })
}
