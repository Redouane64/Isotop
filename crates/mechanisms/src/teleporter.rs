// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Areas that put players somewhere else.

use physics_api::{Bounds, PlayerState};
use world::{Arrival, EntityId, EntityType, Error, Meaning, PlayerId, Vec3, World};

const NAME: &str = "teleporter";
/// How many others a check looks at, so that a hostile map can't hold up loading.
const MAX_CHECKED: usize = 1000;

pub fn teleporter() -> EntityType {
    EntityType::new(
        NAME,
        "Puts players who enter an area somewhere else at once. Activating it turns it off or on",
    )
    .with_icon("trigger")
    .property("min", Vec3::ZERO, "The lowest corner of the area")
    .unit("m", 0.25)
    .means(Meaning::Place)
    .property("max", Vec3::ZERO, "The highest corner of the area")
    .unit("m", 0.25)
    .means(Meaning::Place)
    .property("exit", Vec3::ZERO, "Where their feet arrive")
    .unit("m", 0.25)
    .means(Meaning::Place)
    .property("facing", 0.0, "Where they look when they arrive")
    .unit("degrees", 45.0)
    .means(Meaning::Facing)
    .property(
        "turns",
        true,
        "They look along `facing` when they arrive. If false, they look where they did before",
    )
    .property(
        "keep_speed",
        false,
        "They go on as fast as before, and turn with their look. If false, they stand still",
    )
    .property("on", true, "Whether it works")
    .links("target", "What it activates when it puts someone elsewhere")
    .activatable()
    .also_check(leads_out)
    .logic(run)
}

fn run(world: &mut World, id: EntityId) -> Result<(), Error> {
    let mut on: bool = world.get(id, "on")?;
    if world.take_activation(id)? {
        on = !on;
        world.set(id, "on", on)?;
    }
    if !on {
        return Ok(());
    }
    let area = area(world, id)?;
    let inside = world.players().iter();
    let inside = inside.filter(|player| player.state.bounds().overlaps(&area));
    let inside: Vec<PlayerId> = inside.map(|player| player.id).collect();
    if inside.is_empty() {
        return Ok(());
    }
    let facing: f64 = world.get(id, "facing")?;
    let arrival = Arrival {
        feet: world.get(id, "exit")?,
        yaw: world
            .get::<bool>(id, "turns")?
            .then(|| facing.to_radians() as f32),
        keeps_speed: world.get(id, "keep_speed")?,
    };
    // Whoever arrives takes up the room, so nobody else can in the same step.
    let sent = inside
        .into_iter()
        .find(|player| world.put_player(*player, arrival));
    if sent.is_some() {
        world.set_user(id, sent)?;
        world.activate_linked(id, "target")?;
    }
    Ok(())
}

fn area(world: &World, id: EntityId) -> Result<Bounds, Error> {
    Ok(Bounds {
        min: world.get(id, "min")?,
        max: world.get(id, "max")?,
    })
}

/// Whoever arrives in a teleporter would be sent on again and again.
fn leads_out(world: &World, id: EntityId) -> Result<(), Error> {
    let arrived = PlayerState::at(world.get(id, "exit")?).bounds();
    let is_teleporter = |id: &EntityId| world.type_of(*id).is_ok_and(|t| t.name() == NAME);
    let others = world.ids().filter(is_teleporter).take(MAX_CHECKED);
    for other in [id].into_iter().chain(others) {
        if !area(world, other)?.overlaps(&arrived) {
            continue;
        }
        let whose = match world.name(other)? {
            _ if other == id => "its own area".into(),
            "" => "the area of another teleporter".into(),
            name => format!("the area of the teleporter {name:?}"),
        };
        return Err(Error::Logic(format!(
            "whoever arrives at the \"exit\" is in {whose}, which sends them on at once: \
             move one of them"
        )));
    }
    Ok(())
}
