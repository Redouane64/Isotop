// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Trains, which go from stop to stop.

use crate::{NOTICE, seconds_to_steps, steps};
use physics_api::Motion;
use world::{EntityId, EntityType, Error, Meaning, Vec3, World};

pub fn train() -> EntityType {
    EntityType::new(
        "train",
        "Carries players from stop to stop. Activating it starts it, or lets it stay at the \
         next stop",
    )
    .with_icon("train")
    .property("first", None, "The stop it goes to first")
    .refers_to("stop")
    .property("speed", 3.0, "How fast it goes")
    .unit("m/s", 0.5)
    .range(0.0, 36.0)
    .property("runs", false, "Starts by itself")
    .state("begun", false, "Its logic has run before")
    .state("going", false, "It is to go on after the next stop")
    .state("travelling", false, "It is on its way, or will leave soon")
    .state("goal", None, "The stop it goes to next")
    .needs_shapes()
    .activatable()
    .logic(run)
}

pub fn stop() -> EntityType {
    EntityType::new("stop", "A place where trains stop")
        .with_icon("flag")
        .property(
            "move",
            Vec3::ZERO,
            "How far from where the map puts the train",
        )
        .unit("m", 0.25)
        .means(Meaning::Way)
        .property(
            "next",
            None,
            "The stop after this one. Without one, the train stays",
        )
        .refers_to("stop")
        .property(
            "wait",
            0.0,
            "Seconds until the train goes on. If negative, it stays until it is activated",
        )
        .unit("s", 0.5)
        .links("target", "What arriving here activates")
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let now = world.tick();
    let body = *world.body(id)?;
    let mut going: bool = world.get(id, "going")?;
    let mut travelling: bool = world.get(id, "travelling")?;
    let mut goal: Option<EntityId> = world.get(id, "goal")?;
    // By then even distant players know that it starts, and see it do so smoothly.
    let mut pause = seconds_to_steps(world, NOTICE);

    let mut toggled = world.take_activation(id)?;
    if !world.get(id, "begun")? {
        world.set(id, "begun", true)?;
        toggled |= world.get::<bool>(id, "runs")?;
    }
    going ^= toggled;

    let leaves = if body.blocked {
        // Tries again from where it is.
        true
    } else if travelling
        && body.motion.has_arrived(now)
        && let Some(here) = goal
    {
        goal = world.get(here, "next")?;
        match steps(world, here, "wait")? {
            Some(wait) => pause = pause.max(wait),
            None => going = false,
        }
        going &= goal.is_some();
        travelling = going;
        world.activate_linked(here, "target")?;
        going
    } else if toggled && !going && !body.motion.has_started(now) {
        // It had not left yet.
        travelling = false;
        world.body_mut(id)?.motion = Motion::still(body.motion.at(now));
        false
    } else {
        going && !travelling
    };
    if leaves {
        goal = goal.or(world.get(id, "first")?);
        travelling = goal.is_some();
        going &= travelling;
        if let Some(stop) = goal {
            let to: Vec3 = world.get(stop, "move")?;
            let speed: f64 = world.get(id, "speed")?;
            let per_step = (speed * world.step_length().as_secs_f64()) as f32;
            let here = Motion::still(body.motion.at(now));
            let start = now.saturating_add(pause);
            world.body_mut(id)?.motion = here.towards(start, to, per_step);
        }
    }
    world.set(id, "going", going)?;
    world.set(id, "travelling", travelling)?;
    world.set(id, "goal", goal)
}
