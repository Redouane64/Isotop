// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The parts of a map that move and react: doors, lifts, trains, levers, wheels,
//! buttons, trigger areas, relays, lamps, wind and currents, lights that move, sounds, areas
//! with a sound or an echo, teleporters and things that break.
//! `docs/maps.md` describes them.
//!
//! They start each other with [`World::activate_linked`]. Whatever is activated
//! reacts when its own logic runs, once a step, so that things that start each
//! other in a circle never hold up the game.

mod breakable;
mod carried_light;
mod flow;
mod follower;
mod hinge;
mod lamp;
mod music;
mod rotor;
mod slide;
mod sounds;
mod starter;
mod teleporter;
mod train;
mod turning;
mod wheel;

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
            hinge::swinging_door(),
            hinge::lever(),
            wheel::wheel(),
            rotor::rotor(),
            starter::button(),
            starter::trigger(),
            starter::relay(),
            teleporter::teleporter(),
            train::train(),
            train::stop(),
            follower::follower(),
            breakable::breakable(),
            music::music(),
            lamp::lamp(),
            flow::flow(),
            carried_light::carried_light(),
            sounds::sound_source(),
            sounds::random_sound(),
            sounds::sound_area(),
        ] {
            types.register(entity_type)?;
        }
        Ok(())
    }
}

/// How close a player has to come to touch something, in metres.
const REACH: f32 = 0.05;

/// Lifts, trains and what turns on and on start this many seconds after it is decided. By then even
/// distant players know about it, and see them start smoothly.
const NOTICE: f64 = 0.25;

/// The step of something that never happens.
const NEVER: f64 = -1.0;

/// The space that an entity's shapes take up now, and a little around it.
fn reach_of(world: &World, id: EntityId) -> Result<Bounds, Error> {
    let bounds = world.bounds(id)?;
    Ok(Bounds {
        min: bounds.min - Vec3::splat(REACH),
        max: bounds.max + Vec3::splat(REACH),
    })
}

/// Whether a player has come into an area that nobody was in one step ago, who then
/// counts as the user of the entity. The entity needs the state `touched`. Nobody touches
/// what is hidden or still waits to appear.
fn newly_touched(world: &mut World, id: EntityId, area: Bounds) -> Result<bool, Error> {
    let absent = world.body(id).is_ok_and(|body| !body.is_touchable());
    let mut players = world.players().iter().filter(|_| !absent);
    let player = players.find(|player| player.state.bounds().overlaps(&area));
    let player = player.map(|player| player.id);
    let touched = player.is_some();
    let before: bool = world.get(id, "touched")?;
    if touched != before {
        world.set(id, "touched", touched)?;
        if touched {
            world.set_user(id, player)?;
        }
    }
    Ok(touched && !before)
}

/// A property in seconds as a number of steps. `None` if it is negative.
fn steps(world: &World, id: EntityId, property: &str) -> Result<Option<u32>, Error> {
    let seconds: f64 = world.get(id, property)?;
    Ok((seconds >= 0.0).then(|| seconds_to_steps(world, seconds)))
}

fn seconds_to_steps(world: &World, seconds: f64) -> u32 {
    (seconds / world.step_length().as_secs_f64()).round() as u32
}
