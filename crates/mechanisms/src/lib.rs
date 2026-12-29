// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The parts of a map that move and react: doors, lifts, buttons, trigger areas
//! and relays. `docs/maps.md` describes them.
//!
//! They start each other with [`World::activate_linked`]. Whatever is activated
//! reacts when its own logic runs, once a step, so that things that start each
//! other in a circle never hold up the game.

mod slide;
mod starter;

use modules::{Info, Module, RegisterError, Registry};
use physics_api::Bounds;
use world::{EntityId, EntityTypes, Error, Vec3, World};

pub struct MechanismsModule;

impl Module for MechanismsModule {
    fn info(&self) -> Info {
        Info {
            name: "mechanisms",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let types = registry.slot::<EntityTypes>();
        for entity_type in [
            slide::door(),
            slide::lift(),
            starter::button(),
            starter::trigger(),
            starter::relay(),
        ] {
            types.register(entity_type)?;
        }
        Ok(())
    }
}

/// How close a player has to come to touch something, in metres.
const REACH: f32 = 0.05;

/// The space that an entity's shapes take up now, and a little around it.
fn reach_of(world: &World, id: EntityId) -> Result<Bounds, Error> {
    let body = world.body(id)?;
    let place = body.motion.at(world.tick());
    Ok(Bounds {
        min: body.bounds.min + place - Vec3::splat(REACH),
        max: body.bounds.max + place + Vec3::splat(REACH),
    })
}

/// Whether a player has come into an area that nobody was in one step ago. The
/// entity needs the state `touched`.
fn newly_touched(world: &mut World, id: EntityId, area: Bounds) -> Result<bool, Error> {
    let touched = world.players().iter().any(|p| p.overlaps(&area));
    let before: bool = world.get(id, "touched")?;
    if touched != before {
        world.set(id, "touched", touched)?;
    }
    Ok(touched && !before)
}

/// A property in seconds as a number of steps. `None` if it is negative.
fn steps(world: &World, id: EntityId, property: &str) -> Result<Option<u32>, Error> {
    let seconds: f64 = world.get(id, property)?;
    let steps = (seconds / world.step_length().as_secs_f64()).round();
    Ok((seconds >= 0.0).then_some(steps as u32))
}
