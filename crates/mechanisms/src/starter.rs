// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Buttons, trigger areas and relays: they activate others.

use crate::slide::hold;
use crate::{NEVER, newly_touched, reach_of, steps};
use physics_api::Bounds;
use world::{EntityId, EntityType, Error, Meaning, Vec3, World};

pub fn button() -> EntityType {
    starter(EntityType::new(
        "button",
        "Activates others when a player touches or uses it",
    ))
    .with_icon("button")
    .property("wait", 1.0, WAIT)
    .unit("s", 0.5)
    .property("touch", true, "Players start it by touching it")
    .property("use", false, "Players start it with the use key")
    .state("touched", false, "A player touches it")
    .needs_shapes()
    .logic(|world, id| {
        let area = reach_of(world, id)?;
        let touched = newly_touched(world, id, area)? && world.get(id, "touch")?;
        let used = world.take_press(id)? && world.get(id, "use")?;
        if run(world, id, touched || used)? {
            world.body_mut(id)?.pressed = Some(world.tick());
        }
        Ok(())
    })
}

pub fn trigger() -> EntityType {
    starter(EntityType::new(
        "trigger",
        "Activates others when a player enters an area that nobody is in",
    ))
    .with_icon("trigger")
    .property("min", Vec3::ZERO, "The lowest corner of the area")
    .unit("m", 0.25)
    .means(Meaning::Place)
    .property("max", Vec3::ZERO, "The highest corner of the area")
    .unit("m", 0.25)
    .means(Meaning::Place)
    .property("wait", 1.0, WAIT)
    .unit("s", 0.5)
    .property(
        "holds",
        false,
        "Doors, lifts and levers that it activates stay open as long as somebody is inside",
    )
    .links("left", "What it activates when nobody is inside any more")
    .state("touched", false, "A player is in the area")
    .state("active", false, "It has reacted to whoever is inside")
    .logic(watch)
}

fn watch(world: &mut World, id: EntityId) -> Result<(), Error> {
    let (min, max) = (world.get(id, "min")?, world.get(id, "max")?);
    let entered = newly_touched(world, id, Bounds { min, max })?;
    let inside: bool = world.get(id, "touched")?;
    let mut active: bool = world.get(id, "active")?;
    let holds: bool = world.get(id, "holds")?;
    // Whoever comes back too early for it to work again is noticed a little later.
    let started = entered || holds && inside && !active;
    if run(world, id, started)? {
        active = true;
        world.set(id, "active", true)?;
    }
    if !active || world.get::<f64>(id, "due")? != NEVER {
        return Ok(());
    }
    if !inside {
        world.set(id, "active", false)?;
        world.activate_linked(id, "left")?;
    } else if holds {
        for target in world.linked(id, "target")? {
            hold(world, target)?;
        }
    }
    Ok(())
}

pub fn relay() -> EntityType {
    starter(EntityType::new(
        "relay",
        "Activates others some time after something activates it",
    ))
    .with_icon("link")
    .property("wait", 0.0, WAIT)
    .unit("s", 0.5)
    .activatable()
    .logic(|world, id| {
        let activated = world.take_activation(id)?;
        run(world, id, activated).map(|_| ())
    })
}

const WAIT: &str = "Seconds until it works again. If negative, it works only once";

fn starter(entity_type: EntityType) -> EntityType {
    entity_type
        .links("target", "What it activates")
        .property("delay", 0.0, "Seconds until it does")
        .unit("s", 0.25)
        .range(0.0, None)
        .state("ready", 0.0, "The step from which it works again")
        .state("due", NEVER, "The step at which it activates others")
}

/// Returns whether it reacted to being started.
fn run(world: &mut World, id: EntityId, started: bool) -> Result<bool, Error> {
    let now = f64::from(world.tick());
    let mut reacts = false;
    if started && world.get::<f64>(id, "due")? == NEVER {
        let ready: f64 = world.get(id, "ready")?;
        reacts = ready != NEVER && now >= ready;
        if reacts {
            let ready = steps(world, id, "wait")?.map_or(NEVER, |wait| now + f64::from(wait));
            let delay = steps(world, id, "delay")?.unwrap_or(0);
            world.set(id, "ready", ready)?;
            world.set(id, "due", now + f64::from(delay))?;
        }
    }
    let due: f64 = world.get(id, "due")?;
    if due != NEVER && now >= due {
        world.set(id, "due", NEVER)?;
        world.activate_linked(id, "target")?;
    }
    Ok(reacts)
}
